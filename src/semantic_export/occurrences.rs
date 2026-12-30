//! Occurrence and diagnostic records for one symbol span.

use std::collections::HashSet;

use crate::Backend;
use crate::symbol_map::{
    CallbackOrigin, ClassRefContext, DocblockMemberRef, MappedSource, SelfStaticParentKind,
    SymbolKind, SymbolMap,
};
use crate::types::FileContext;

use super::calls::{
    MemberTargetResolver, declared_constant_symbol, declared_member_kind, member_occurrence_kind,
};
use super::ranges::{enclosing_class, function_fqn, self_reference_name};
use super::{
    ByteRange, ExportDiagnostic, ExportDiagnosticKind, ExportOccurrence, MemberTargetMemo,
    OccurrenceKind,
};

pub(super) struct SpanExportContext<'a> {
    pub(super) backend: &'a Backend,
    pub(super) uri: &'a str,
    /// The text paired with the map the spans came from (a template's
    /// virtual PHP), so every offset a span records indexes it.
    pub(super) mapped_source: MappedSource<'a>,
    pub(super) file_context: &'a FileContext,
    /// The map the spans came from.
    pub(super) symbol_map: &'a SymbolMap,
    pub(super) variable_definition_offsets: Option<&'a HashSet<u32>>,
}

impl SpanExportContext<'_> {
    fn is_variable_definition(&self, offset: u32) -> bool {
        self.variable_definition_offsets.map_or_else(
            || {
                self.symbol_map
                    .var_defs
                    .iter()
                    .any(|definition| definition.offset == offset)
            },
            |offsets| offsets.contains(&offset),
        )
    }
}

#[derive(Default)]
pub(super) struct SpanExportOutput {
    pub(super) member_targets: MemberTargetMemo,
    pub(super) occurrences: Vec<ExportOccurrence>,
    pub(super) diagnostics: Vec<ExportDiagnostic>,
}

pub(super) fn export_span(
    export_context: &SpanExportContext<'_>,
    span: &crate::symbol_map::SymbolSpan,
    output: &mut SpanExportOutput,
) {
    let backend = export_context.backend;
    let source = export_context.mapped_source.text();
    let context = export_context.file_context;
    let range = ByteRange {
        start: span.start,
        end: span.end,
    };
    let own_member = backend.docblock_member_access(context, span);
    let span = own_member.as_ref().unwrap_or(span);
    match &span.kind {
        SymbolKind::ClassReference {
            name,
            is_fqn,
            context: class_context,
        } => {
            // A `@template` parameter written where a type goes names no
            // class, so it is not a class occurrence at all.
            if !is_fqn
                && export_context
                    .symbol_map
                    .find_template_def(name, span.start)
                    .is_some()
            {
                return;
            }
            let written = name.to_string();
            let resolved = if *is_fqn {
                backend.find_or_load_class(name.trim_start_matches('\\'))
            } else {
                let loader = backend.class_loader_with(
                    &context.classes,
                    context.use_map_at(span.start),
                    context.namespace_at(span.start),
                );
                loader(name)
            };
            if resolved.is_none()
                && let Some(constant) = backend.docblock_constant_fqn(
                    context,
                    name,
                    *is_fqn,
                    *class_context,
                    span.start,
                )
            {
                output.occurrences.push(ExportOccurrence {
                    kind: OccurrenceKind::Constant,
                    range,
                    name: written,
                    resolved_symbol: Some(constant),
                    candidate_symbols: Vec::new(),
                    is_definition: false,
                });
                return;
            }
            let symbol = resolved.as_ref().map(|class| class.fqn().to_string());
            output.occurrences.push(ExportOccurrence {
                kind: if *class_context == ClassRefContext::UseImport {
                    OccurrenceKind::Import
                } else if *class_context == ClassRefContext::TypeHint {
                    OccurrenceKind::Type
                } else {
                    OccurrenceKind::Class
                },
                range,
                name: written.clone(),
                resolved_symbol: symbol,
                candidate_symbols: Vec::new(),
                is_definition: false,
            });
            if resolved.is_none()
                && !matches!(
                    class_context,
                    ClassRefContext::TypeOperatorOperand
                        | ClassRefContext::DocblockSee
                        | ClassRefContext::Annotation
                )
            {
                output.diagnostics.push(ExportDiagnostic {
                    kind: ExportDiagnosticKind::UnresolvedClass,
                    range,
                    message: format!("unresolved class-like symbol `{written}`"),
                });
            }
        }
        SymbolKind::ClassDeclaration { name } => {
            if let Some(class) = enclosing_class(&context.classes, span.start) {
                output.occurrences.push(ExportOccurrence {
                    kind: OccurrenceKind::Class,
                    range,
                    name: name.to_string(),
                    resolved_symbol: Some(class.fqn().to_string()),
                    candidate_symbols: Vec::new(),
                    is_definition: true,
                });
            }
        }
        SymbolKind::FunctionCall {
            name,
            is_definition,
            is_docblock_reference,
            callback,
        } => {
            let loader = backend.function_loader_with(
                context.resolved_names.as_deref(),
                context.use_map_at(span.start),
                &context.symbol_imports_at(span.start).functions,
                context.namespace_at(span.start),
            );
            let function = loader(name, span.start);
            let symbol = function.as_ref().map(function_fqn);
            output.occurrences.push(ExportOccurrence {
                kind: OccurrenceKind::Function,
                range,
                name: name.to_string(),
                resolved_symbol: symbol,
                candidate_symbols: Vec::new(),
                is_definition: *is_definition,
            });
            // A Drupal callback may name an invokable class or a service,
            // and a compared callback need not name a function that exists.
            if !is_definition
                && function.is_none()
                && !is_docblock_reference
                && !matches!(
                    callback,
                    Some(CallbackOrigin::Drupal | CallbackOrigin::Compared)
                )
            {
                output.diagnostics.push(ExportDiagnostic {
                    kind: ExportDiagnosticKind::UnresolvedFunction,
                    range,
                    message: format!("unresolved function `{name}`"),
                });
            }
        }
        SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            is_method_call,
            docblock_ref,
            is_array_callable,
            ..
        } => {
            let subject = subject_text.as_str(export_context.mapped_source);
            // A repository call's field name is the entity's property the
            // field maps, as a record's attribute or a form field is the
            // property it names.
            let kind = if matches!(
                docblock_ref,
                DocblockMemberRef::EntityField
                    | DocblockMemberRef::YiiAttribute
                    | DocblockMemberRef::YiiProperty { .. }
            ) {
                OccurrenceKind::Property
            } else if matches!(
                docblock_ref,
                DocblockMemberRef::PhpUnit
                    | DocblockMemberRef::PhpUnitDataProvider { .. }
                    | DocblockMemberRef::Codeception
            ) {
                // Test metadata only ever names a method, written without
                // parentheses (`@covers ::find`, `#[Before('login')]`).
                OccurrenceKind::Method
            } else {
                member_occurrence_kind(source, range, *is_static, *is_method_call)
            };
            let mut candidate_symbols = MemberTargetResolver {
                backend,
                context,
                source,
                memo: &mut output.member_targets,
            }
            .resolve_all(
                subject,
                *is_static,
                span.start,
                member_name,
                kind,
                *docblock_ref,
            );
            let target = (candidate_symbols.len() == 1).then(|| candidate_symbols.remove(0));
            let unresolved = target.is_none() && candidate_symbols.is_empty();
            // A string naming no method of a mock is an ordinary argument
            // (`$gate->allows('update')`), not an occurrence of anything,
            // and so is a key of an array passed to something other than a
            // repository, or a name passed to the `get()` of something
            // other than a record, or a field helper's string given
            // something other than a form model, or a form callback's
            // `'::method'` outside a form.  A pair of strings that names no
            // method (`['self', 'static']`) is a plain array, not a
            // callable.
            if unresolved
                && (*is_array_callable
                    || matches!(
                        docblock_ref,
                        DocblockMemberRef::MockedMethod
                            | DocblockMemberRef::EntityField
                            | DocblockMemberRef::YiiAttribute
                            | DocblockMemberRef::YiiProperty { form_model: true }
                            | DocblockMemberRef::FormCallback
                    ))
            {
                return;
            }
            output.occurrences.push(ExportOccurrence {
                kind,
                range,
                name: member_name.to_string(),
                resolved_symbol: target,
                candidate_symbols,
                is_definition: false,
            });
            if unresolved && !docblock_ref.tolerates_missing_target() {
                output.diagnostics.push(ExportDiagnostic {
                    kind: ExportDiagnosticKind::UnresolvedMember,
                    range,
                    message: format!("unresolved member `{member_name}` on `{subject}`"),
                });
            }
        }
        SymbolKind::NamedArgument { name, .. } => {
            // A label that fills a promoted parameter is an occurrence of the
            // property that parameter declares.  A label filling a plain
            // parameter names a parameter, which has no exported kind, so it
            // is left out rather than mislabelled as a property.
            let declaration = backend.named_argument_location(export_context.uri, source, span);
            if let Some(declaration) = declaration.filter(|d| d.promotes_property) {
                output.occurrences.push(ExportOccurrence {
                    kind: OccurrenceKind::Property,
                    range,
                    name: name.to_string(),
                    resolved_symbol: declaration
                        .class
                        .map(|class| format!("{}::{}", class, name)),
                    candidate_symbols: Vec::new(),
                    is_definition: false,
                });
            }
        }
        SymbolKind::MemberDeclaration {
            name, is_static, ..
        } => {
            if let Some(class) = enclosing_class(&context.classes, span.start) {
                let kind = declared_member_kind(class, name, *is_static);
                output.occurrences.push(ExportOccurrence {
                    kind,
                    range,
                    name: name.to_string(),
                    resolved_symbol: Some(format!("{}::{name}", class.fqn())),
                    candidate_symbols: Vec::new(),
                    is_definition: true,
                });
            }
        }
        SymbolKind::ConstantReference {
            name,
            is_definition,
        } => {
            let resolved = backend.resolve_constant_fqn_at(
                name,
                context.resolved_names.as_deref(),
                span.start,
                context.use_map_at(span.start),
                &context.symbol_imports_at(span.start).constants,
                context.namespace_at(span.start),
            );
            let unresolved = !is_definition && resolved.is_none();
            let symbol = if *is_definition {
                Some(declared_constant_symbol(source, context, range, name))
            } else {
                resolved
            };
            output.occurrences.push(ExportOccurrence {
                kind: OccurrenceKind::Constant,
                range,
                name: name.to_string(),
                resolved_symbol: symbol,
                candidate_symbols: Vec::new(),
                is_definition: *is_definition,
            });
            if unresolved {
                output.diagnostics.push(ExportDiagnostic {
                    kind: ExportDiagnosticKind::UnresolvedConstant,
                    range,
                    message: format!("unresolved constant `{name}`"),
                });
            }
        }
        SymbolKind::Variable { name } | SymbolKind::CompactVariable { name } => {
            output.occurrences.push(ExportOccurrence {
                kind: OccurrenceKind::Variable,
                range,
                name: name.to_string(),
                resolved_symbol: None,
                candidate_symbols: Vec::new(),
                is_definition: export_context.is_variable_definition(span.start),
            });
        }
        SymbolKind::SelfStaticParent(keyword) => {
            let class = enclosing_class(&context.classes, span.start);
            let symbol = class.and_then(|class| match keyword {
                SelfStaticParentKind::Parent => class.parent_class.map(|name| name.to_string()),
                _ => Some(class.fqn().to_string()),
            });
            output.occurrences.push(ExportOccurrence {
                kind: OccurrenceKind::Class,
                range,
                name: self_reference_name(*keyword).to_string(),
                resolved_symbol: symbol,
                candidate_symbols: Vec::new(),
                is_definition: false,
            });
        }
        _ => {}
    }
}

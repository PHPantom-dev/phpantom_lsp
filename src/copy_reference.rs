//! The `phpantom.symbolReference` command: the fully qualified reference of
//! the symbol under the cursor, written the way PhpStorm's Copy Reference
//! writes it (`\App\User`, `\App\User::save()`, `\App\User::$name`,
//! `\App\User::MAX`, `\App\helper()`, `\App\VERSION`).
//!
//! A declaration names itself.  A usage names what it resolves to: a class
//! name is resolved against the file's imports, a function or constant the
//! way PHP looks it up (in the current namespace, then the global one), and
//! a member through go-to-definition, so `$user->save()` copies the class
//! that actually declares `save()`.  A member go-to-definition finds no
//! declaration for, such as one a built-in class declares, is looked up on
//! the classes its receiver resolves to instead.

use tower_lsp_server::gen_lsp_types::Position;

use crate::Backend;
use crate::class_lookup::{Fqn, ResolvedClassLoader};
use crate::hover::{MemberKindForOrigin, find_declaring_class};
use crate::references::{AccessReceiver, MemberRefKind};
use crate::symbol_map::{SelfStaticParentKind, SymbolKind, SymbolSpan};
use crate::text_position::{offset_to_position, position_to_offset};
use crate::types::{ANONYMOUS_CLASS_PREFIX, ClassInfo};
use crate::util::build_fqn;

/// The command the editor sends, with the document URI and the cursor
/// position as its arguments, to ask for the reference under the cursor.
pub(crate) const SYMBOL_REFERENCE_COMMAND: &str = "phpantom.symbolReference";

impl Backend {
    /// The reference of the symbol under the cursor, or `None` when the
    /// cursor is not on a class, member, function, constant, or namespace,
    /// or on one that does not resolve.
    pub fn symbol_reference(&self, uri: &str, content: &str, position: Position) -> Option<String> {
        let span = self.lookup_symbol_at_position(uri, content, position)?;
        self.declared_reference(uri, &span)
            .or_else(|| self.used_reference(uri, content, &span))
    }

    /// The reference of the symbol `span` declares.
    fn declared_reference(&self, uri: &str, span: &SymbolSpan) -> Option<String> {
        match &span.kind {
            SymbolKind::ClassDeclaration { name } => {
                Some(qualify(&self.declared_fqn(uri, span.start, name)))
            }
            SymbolKind::NamespaceDeclaration { name } => Some(qualify(name)),
            SymbolKind::MemberDeclaration {
                name,
                is_static,
                is_method,
            } => {
                let class = self.member_class_fqn_at(uri, span.start)?;
                let member = match MemberRefKind::of_declaration(*is_static, *is_method) {
                    MemberRefKind::Method => format!("{name}()"),
                    MemberRefKind::Property => format!("${name}"),
                    _ => name.to_string(),
                };
                Some(format!("{}::{member}", qualify(&class)))
            }
            SymbolKind::Variable { name } if self.is_promoted_property_param(uri, span.start) => {
                let class = self.class_fqn_at(uri, span.start)?;
                Some(format!("{}::${name}", qualify(&class)))
            }
            SymbolKind::FunctionCall {
                name,
                is_definition: true,
                ..
            } => Some(format!(
                "{}()",
                qualify(&self.declared_fqn(uri, span.start, name))
            )),
            SymbolKind::ConstantReference {
                name,
                is_definition: true,
            } => Some(qualify(&self.constant_fqn_at(uri, span.start, name))),
            _ => None,
        }
    }

    /// The reference of the symbol `span` uses.
    fn used_reference(&self, uri: &str, content: &str, span: &SymbolSpan) -> Option<String> {
        match &span.kind {
            SymbolKind::ClassReference {
                name, is_fqn: true, ..
            } => Some(qualify(name)),
            SymbolKind::ClassReference { name, .. } => {
                let file = self.file_context(uri);
                // A `@template` parameter or a `@phpstan-type` alias written
                // where a type goes names no class.
                let names_no_class = self
                    .symbol_map_for(uri)
                    .is_some_and(|map| map.find_template_def(name, span.start).is_some())
                    || file
                        .classes
                        .iter()
                        .any(|class| class.type_aliases.contains_key(name));
                (!names_no_class).then(|| qualify(&file.resolve_name_at(name, span.start)))
            }
            SymbolKind::SelfStaticParent(kind) => {
                let context = self.file_context(uri);
                let class =
                    crate::class_lookup::find_class_at_offset(&context.classes, span.start)?;
                let fqn = match kind {
                    SelfStaticParentKind::Parent => class.parent_class?.to_string(),
                    SelfStaticParentKind::Self_ | SelfStaticParentKind::Static => {
                        named_class_fqn(class)?
                    }
                    SelfStaticParentKind::This => return None,
                };
                Some(qualify(&fqn))
            }
            SymbolKind::FunctionCall {
                name,
                is_docblock_reference,
                ..
            } => {
                let file = self.file_context(uri);
                // A bare `name()` in `@see` names the documented class's own
                // member before a function, as go-to-definition reads it.
                if *is_docblock_reference
                    && let Some((class, kind)) = self.docblock_scope_member(&file, span.start, name)
                {
                    let class_loader = self.resolved_class_loader(&file);
                    return self.class_member_reference(&class, name, kind.into(), &class_loader);
                }
                let function = self.resolve_function_name_at(
                    name,
                    file.resolved_names.as_deref(),
                    span.start,
                    file.use_map_at(span.start),
                    &file.symbol_imports_at(span.start).functions,
                    file.namespace_at(span.start),
                )?;
                let fqn = build_fqn(&function.name, function.namespace.as_deref());
                Some(format!("{}()", qualify(&fqn)))
            }
            SymbolKind::ConstantReference { name, .. } => {
                let file = self.file_context(uri);
                let fqn = self.resolve_constant_fqn_at(
                    name,
                    file.resolved_names.as_deref(),
                    span.start,
                    file.use_map_at(span.start),
                    &file.symbol_imports_at(span.start).constants,
                    file.namespace_at(span.start),
                )?;
                Some(qualify(&fqn))
            }
            SymbolKind::MemberAccess { .. } => self
                .definition_reference(uri, content, span)
                .or_else(|| self.receiver_member_reference(uri, content, span)),
            _ => None,
        }
    }

    /// The reference of the declaration go-to-definition finds for `span`.
    fn definition_reference(&self, uri: &str, content: &str, span: &SymbolSpan) -> Option<String> {
        let position = offset_to_position(content, span.start as usize);
        self.resolve_definition(uri, content, position)
            .into_iter()
            .find_map(|definition| {
                let definition_uri = definition.uri.to_string();
                // A declaration in this file is read from the text the
                // cursor position belongs to, which may be unsaved.
                let definition_content = if definition_uri == uri {
                    content.to_string()
                } else {
                    self.get_file_content(&definition_uri)?
                };
                match self.lookup_symbol_at_position(
                    &definition_uri,
                    &definition_content,
                    definition.range.start,
                ) {
                    Some(declaration) => self.declared_reference(&definition_uri, &declaration),
                    // A file nobody has opened has no symbol map, but the
                    // classes loaded from it record where each member's
                    // name starts.
                    None => self.member_reference_at(
                        &definition_uri,
                        position_to_offset(&definition_content, definition.range.start),
                    ),
                }
            })
    }

    /// The reference of the member whose name starts at `offset` in one of
    /// the classes loaded from `uri`.
    fn member_reference_at(&self, uri: &str, offset: u32) -> Option<String> {
        self.shared_classes_for_uri(uri)?.iter().find_map(|class| {
            let member = class
                .methods
                .iter()
                .find(|method| method.name_offset == offset)
                .map(|method| format!("{}()", method.name))
                .or_else(|| {
                    class
                        .properties
                        .iter()
                        // Go-to-definition lands on the name, the class
                        // model records the `$` before it.
                        .find(|property| {
                            property.name_offset == offset || property.name_offset + 1 == offset
                        })
                        .map(|property| format!("${}", property.name))
                })
                .or_else(|| {
                    class
                        .constants
                        .iter()
                        .find(|constant| constant.name_offset == offset)
                        .map(|constant| constant.name.to_string())
                })?;
            Some(format!("{}::{member}", qualify(&named_class_fqn(class)?)))
        })
    }

    /// The reference of the member a `MemberAccess` span names, looked up
    /// on the classes its receiver resolves to, for a member
    /// go-to-definition finds no declaration for, such as one an embedded
    /// stub declares: those have no file to go to.
    fn receiver_member_reference(
        &self,
        uri: &str,
        content: &str,
        span: &SymbolSpan,
    ) -> Option<String> {
        let SymbolKind::MemberAccess {
            subject_text,
            member_name,
            is_static,
            is_method_call,
            docblock_ref,
            ..
        } = &span.kind
        else {
            return None;
        };
        let kind = MemberRefKind::of_access(span)?;
        let receiver = AccessReceiver {
            subject_text: subject_text.as_str(self.symbol_map_source(uri, content)?),
            is_static: *is_static,
            docblock_ref: *docblock_ref,
            member: crate::inheritance::AccessedMember::of(
                member_name,
                *is_method_call,
                *is_static,
            ),
        };
        let file = self.file_context(uri);
        let class_loader = self.resolved_class_loader(&file);
        self.member_receiver_fqns(receiver, &file, span.start, content)
            .iter()
            .find_map(|fqn| {
                let class = class_loader(Fqn::new(fqn))?;
                self.class_member_reference(&class, member_name, kind, &class_loader)
            })
    }

    /// The reference of the member of `class` an access of `kind` to `name`
    /// reads, named by the class that declares it.
    fn class_member_reference(
        &self,
        class: &ClassInfo,
        name: &str,
        kind: MemberRefKind,
        class_loader: &ResolvedClassLoader<'_>,
    ) -> Option<String> {
        let resolved = crate::virtual_members::resolve_class_fully_cached(
            class,
            class_loader,
            &self.resolved_class_cache,
        );
        let (member, origin) = accessed_member(&resolved, name, kind)?;
        let declaring = find_declaring_class(class, name, &origin, class_loader);
        Some(format!(
            "{}::{member}",
            qualify(&named_class_fqn(&declaring)?)
        ))
    }

    /// The fully qualified name of `name` declared at `offset`, in the
    /// namespace that encloses it.
    fn declared_fqn(&self, uri: &str, offset: u32, name: &str) -> String {
        let context = self.file_context(uri);
        build_fqn(name, context.namespace_at(offset).as_deref())
    }

    /// The fully qualified name of the class-like a member declared at
    /// `offset` belongs to, including one a class docblock declares
    /// (`@property`, `@method`) before the class itself starts.
    fn member_class_fqn_at(&self, uri: &str, offset: u32) -> Option<String> {
        let context = self.file_context(uri);
        crate::references::enclosing_class_for_member(&context.classes, offset)
            .and_then(named_class_fqn)
    }

    /// The fully qualified name of the class-like that encloses `offset`.
    fn class_fqn_at(&self, uri: &str, offset: u32) -> Option<String> {
        let context = self.file_context(uri);
        crate::class_lookup::find_class_at_offset(&context.classes, offset)
            .and_then(named_class_fqn)
    }
}

/// The fully qualified name of `class`, or `None` for an anonymous class,
/// whose name the parser makes up from where it is declared.
fn named_class_fqn(class: &ClassInfo) -> Option<String> {
    (!class.name.starts_with(ANONYMOUS_CLASS_PREFIX)).then(|| class.fqn().to_string())
}

/// The member of `class` an access of `kind` reads, written the way a
/// reference writes it (`save()`, `$name`, `MAX`), with the kind of member
/// it is.  An access that does not say which kind it reads (a `@see`
/// target) takes a property, then a constant, then a method, as
/// go-to-definition does.
fn accessed_member(
    class: &ClassInfo,
    name: &str,
    kind: MemberRefKind,
) -> Option<(String, MemberKindForOrigin)> {
    let method = || {
        class
            .get_method_ci(name)
            .map(|method| (format!("{}()", method.name), MemberKindForOrigin::Method))
    };
    let property = || {
        class
            .properties
            .iter()
            .find(|property| property.name == name)
            .map(|property| (format!("${}", property.name), MemberKindForOrigin::Property))
    };
    let constant = || {
        class
            .constants
            .iter()
            .find(|constant| constant.name == name)
            .map(|constant| (constant.name.to_string(), MemberKindForOrigin::Constant))
    };
    match kind {
        MemberRefKind::Method => method(),
        MemberRefKind::Property => property(),
        MemberRefKind::Constant => constant(),
        MemberRefKind::Either => property().or_else(constant).or_else(method),
    }
}

/// Write a name fully qualified, with the leading `\` PHP gives it.
fn qualify(name: &str) -> String {
    format!("\\{}", name.trim_start_matches('\\'))
}

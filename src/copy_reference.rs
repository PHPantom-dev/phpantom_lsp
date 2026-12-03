//! The `phpantom.symbolReference` command: the fully qualified reference of
//! the symbol under the cursor, written the way PhpStorm's Copy Reference
//! writes it (`\App\User`, `\App\User::save()`, `\App\User::$name`,
//! `\App\User::MAX`, `\App\helper()`, `\App\VERSION`).
//!
//! A declaration names itself.  A usage names what it resolves to: a class
//! name is resolved against the file's imports, and a member, function, or
//! constant through go-to-definition, so `$user->save()` copies the class
//! that actually declares `save()`.

use tower_lsp_server::gen_lsp_types::Position;

use crate::Backend;
use crate::symbol_map::{SelfStaticParentKind, SymbolKind, SymbolSpan};
use crate::text_position::{offset_to_position, position_to_offset};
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
        self.declared_reference(uri, content, &span)
            .or_else(|| self.used_reference(uri, content, &span))
    }

    /// The reference of the symbol `span` declares.
    fn declared_reference(&self, uri: &str, content: &str, span: &SymbolSpan) -> Option<String> {
        match &span.kind {
            SymbolKind::ClassDeclaration { name } => {
                Some(qualify(&self.declared_fqn(uri, span.start, name)))
            }
            SymbolKind::NamespaceDeclaration { name } => Some(qualify(name)),
            SymbolKind::MemberDeclaration {
                name, is_method, ..
            } => {
                let class = self.member_class_fqn_at(uri, span.start)?;
                let member = if *is_method {
                    format!("{name}()")
                } else if span.start > 0 && content.as_bytes()[span.start as usize - 1] == b'$' {
                    format!("${name}")
                } else {
                    name.to_string()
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
            SymbolKind::ClassReference { name, is_fqn, .. } => Some(qualify(&if *is_fqn {
                name.to_string()
            } else {
                self.file_context(uri).resolve_name_at(name, span.start)
            })),
            SymbolKind::SelfStaticParent(kind) if *kind != SelfStaticParentKind::This => {
                let context = self.file_context(uri);
                let class = crate::class_lookup::find_class_at_offset(&context.classes, span.start);
                let keyword = match kind {
                    SelfStaticParentKind::Parent => "parent",
                    _ => "self",
                };
                crate::class_lookup::resolve_class_keyword(keyword, class).map(|fqn| qualify(&fqn))
            }
            SymbolKind::FunctionCall { name, .. } => {
                let file = self.file_context(uri);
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
            SymbolKind::MemberAccess { .. } | SymbolKind::ConstantReference { .. } => {
                self.definition_reference(uri, content, span)
            }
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
                    Some(declaration) => {
                        self.declared_reference(&definition_uri, &definition_content, &declaration)
                    }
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
            Some(format!("{}::{member}", qualify(&class.fqn())))
        })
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
            .map(|class| class.fqn().to_string())
    }

    /// The fully qualified name of the class-like that encloses `offset`.
    fn class_fqn_at(&self, uri: &str, offset: u32) -> Option<String> {
        let context = self.file_context(uri);
        crate::class_lookup::find_class_at_offset(&context.classes, offset)
            .map(|class| class.fqn().to_string())
    }
}

/// Write a name fully qualified, with the leading `\` PHP gives it.
fn qualify(name: &str) -> String {
    format!("\\{}", name.trim_start_matches('\\'))
}

//! "Add the docblock Magento's web API reads" code action.
//!
//! A method a web API route reaches that has no docblock, or whose
//! docblock has no `@return`, is reported as one Magento cannot describe
//! (see [`crate::magento::webapi_docblocks`]).  This quickfix writes the
//! docblock from the method's native types, or adds the `@return` from its
//! native return type, in the form Magento reads: classes fully qualified,
//! `null` last, and an array as `mixed[]`.
//!
//! **Code action kind:** `quickfix`.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::code_actions::cursor_context::FunctionKinds;
use crate::code_actions::docblock_edit::function_docblock_at_line;
use crate::magento::webapi_docblocks::WEBAPI_DOCBLOCK_CODE;
use crate::names::qualify_written_type_names;
use crate::php_type::{PhpType, TypeKind};
use crate::text_position::ranges_overlap;

impl Backend {
    /// Offer the docblock Magento's web API reads for each such diagnostic
    /// the request overlaps.
    pub(crate) fn collect_magento_webapi_docblock_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let diagnostics: Vec<&Diagnostic> = params
            .context
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                matches!(&diagnostic.code, Some(Code::String(code)) if code == WEBAPI_DOCBLOCK_CODE)
                    && ranges_overlap(&diagnostic.range, &params.range)
            })
            .collect();
        if diagnostics.is_empty() {
            return;
        }
        let Ok(doc_uri) = uri.parse::<Uri>() else {
            return;
        };
        let file = self.file_context(uri);
        let classes = &file.classes;
        for diagnostic in diagnostics {
            let offset =
                crate::text_position::position_to_byte_offset(content, diagnostic.range.start)
                    as u32;
            let Some((class, method)) = classes.iter().find_map(|class| {
                class
                    .methods
                    .iter()
                    .find(|method| method.name_offset == offset && !method.is_virtual)
                    .map(|method| (class, method))
            }) else {
                continue;
            };
            let class_fqn = class.fqn();
            // Native types are kept as written.
            let namespace = class.file_namespace.as_deref();
            let write = |ty: &PhpType| {
                let qualified = qualify_written_type_names(ty, namespace, &file.use_map);
                doc_type(&qualified, &class_fqn)
            };
            let Some(native_return) = method.native_return_type.as_ref() else {
                continue;
            };
            let return_type = write(native_return);
            let Some(docblock) = function_docblock_at_line(
                content,
                diagnostic.range.start.line as usize,
                FunctionKinds::Named,
            ) else {
                continue;
            };
            let (title, edit) = match &docblock.docblock {
                None => {
                    let mut lines: Vec<String> = method
                        .parameters
                        .iter()
                        .map(|param| {
                            let ty = param
                                .native_type_hint
                                .as_ref()
                                .map_or_else(|| "mixed".to_string(), write);
                            let variadic = if param.is_variadic { "..." } else { "" };
                            format!(
                                "@param {ty} {variadic}${}",
                                param.name.trim_start_matches('$')
                            )
                        })
                        .collect();
                    lines.push(format!("@return {return_type}"));
                    let Some(edit) = docblock.new_docblock_edit(content, &lines) else {
                        continue;
                    };
                    ("Add the docblock Magento's web API reads", edit)
                }
                Some(_) if docblock.return_tag().is_none() => (
                    "Add the @return Magento's web API reads",
                    docblock.add_return_tag_edit(content, &return_type),
                ),
                Some(_) => continue,
            };
            out.push(CodeActionResponse::CodeAction(CodeAction {
                title: title.to_string(),
                kind: Some(CodeActionKind::QuickFix),
                diagnostics: Some(vec![diagnostic.clone()]),
                edit: Some(crate::code_actions::single_edit(
                    doc_uri.clone(),
                    edit.range,
                    edit.new_text,
                )),
                command: None,
                is_preferred: Some(true),
                disabled: None,
                data: None,
                tags: None,
            }));
        }
    }
}

/// `ty`, a native type of a method of `class`, as Magento reads it from a
/// docblock: classes with a leading `\`, `null` last, and an array as
/// `mixed[]`, since Magento takes a bare `array` for a class.
fn doc_type(ty: &PhpType, class: &str) -> String {
    match ty.kind() {
        TypeKind::Nullable(inner) => format!("{}|null", doc_type(inner, class)),
        TypeKind::Union(members) => {
            let mut parts: Vec<String> = members
                .iter()
                .filter(|member| !member.is_null())
                .map(|member| doc_type(member, class))
                .collect();
            if members.iter().any(PhpType::is_null) {
                parts.push("null".to_string());
            }
            parts.join("|")
        }
        TypeKind::StaticType(..) | TypeKind::ThisType(..) => "$this".to_string(),
        TypeKind::Named(name) => match name.to_ascii_lowercase().as_str() {
            "array" | "iterable" => "mixed[]".to_string(),
            "self" => format!("\\{}", class.trim_start_matches('\\')),
            "static" => "$this".to_string(),
            _ if ty.class_name().is_some() => format!("\\{}", name.trim_start_matches('\\')),
            _ => name.to_string(),
        },
        _ => ty.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_types_are_written_the_way_magento_reads_them() {
        let write = |text: &str| doc_type(&PhpType::parse(text), "Acme\\Cart");
        assert_eq!(write("Acme\\Item"), "\\Acme\\Item");
        assert_eq!(write("?Acme\\Item"), "\\Acme\\Item|null");
        assert_eq!(write("null|int"), "int|null");
        assert_eq!(write("array"), "mixed[]");
        assert_eq!(write("self"), "\\Acme\\Cart");
        assert_eq!(write("static"), "$this");
        assert_eq!(write("void"), "void");
        assert_eq!(write("bool"), "bool");
    }
}

//! Completion of the classes and methods Magento's XML files name (see
//! [`super::xml_names`]).

use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionList, CompletionResponse,
    Position, Range, TextEdit,
};

use super::xml_names::{
    XmlKind, class_typing_start, layout_action_subject, method_pair, tag_attribute, xml_kind,
};
use crate::Backend;
use crate::class_lookup::Fqn;
use crate::types::Visibility;
use crate::xml::{TypingSite, typing_site};

impl Backend {
    /// Complete a class name where a Magento file other than a `di.xml`
    /// names one; see [`class_typing_start`].
    pub(crate) fn magento_xml_class_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() {
            return None;
        }
        let kind = xml_kind(uri)?;
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let start = class_typing_start(kind, content, cursor)?;
        self.magento_class_name_completion(
            uri,
            content,
            start,
            position,
            false,
            kind == XmlKind::GraphQl,
        )
    }

    /// The classes and namespaces below the name typed from `start` to
    /// `position`, inserted by their fully-qualified names, and the virtual
    /// types beside them when `virtual_types` is set.  `doubled` is for a
    /// GraphQL schema, whose strings double each backslash.
    pub(crate) fn magento_class_name_completion(
        &self,
        uri: &str,
        content: &str,
        start: usize,
        position: Position,
        virtual_types: bool,
        doubled: bool,
    ) -> Option<CompletionResponse> {
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let written = content.get(start..cursor)?;
        let prefix = if doubled {
            written.replace("\\\\", "\\")
        } else {
            written.to_string()
        };
        let no_imports = std::collections::HashMap::new();
        let (mut items, _) = self.build_class_name_completions(
            crate::completion::context::class_completion::ClassCompletionParams {
                file_use_map: &no_imports,
                file_namespace: &None,
                prefix: &prefix,
                content,
                context: crate::completion::context::class_completion::ClassNameContext::UseImport,
                position,
                affinity_table_override: None,
                uri,
            },
        );
        let range = Range {
            start: crate::text_position::offset_to_position(content, start),
            end: position,
        };
        let double = |text: &mut String| {
            if doubled {
                *text = text.replace('\\', "\\\\");
            }
        };
        for item in &mut items {
            let mut new_text = match item.text_edit.take() {
                Some(CompletionItemTextEdit::TextEdit(edit)) => edit.new_text,
                _ => item
                    .insert_text
                    .clone()
                    .unwrap_or_else(|| item.label.clone()),
            };
            double(&mut new_text);
            if let Some(filter) = &mut item.filter_text {
                double(filter);
            }
            item.insert_text = None;
            item.text_edit = Some(CompletionItemTextEdit::TextEdit(TextEdit {
                range,
                new_text,
            }));
        }
        if virtual_types {
            let typed = prefix.trim_start_matches('\\').as_bytes();
            let config = self.magento_di();
            let mut names: Vec<&str> = config
                .virtual_type_names()
                .filter(|name| {
                    name.as_bytes()
                        .get(..typed.len())
                        .is_some_and(|head| head.eq_ignore_ascii_case(typed))
                })
                .collect();
            names.sort_unstable();
            names.dedup();
            items.extend(names.into_iter().map(|name| CompletionItem {
                label: name.to_string(),
                kind: Some(CompletionItemKind::Class),
                detail: Some(match self.magento_virtual_type_class(name) {
                    Some(class) => format!("virtual type of {class}"),
                    None => "virtual type".to_string(),
                }),
                // Beside the namespaces (`0!_`), ahead of the classes.
                sort_text: Some(format!("0#_{}", name.to_lowercase())),
                filter_text: Some(name.to_string()),
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: name.to_string(),
                })),
                ..CompletionItem::default()
            }));
        }
        (!items.is_empty()).then_some(CompletionResponse::CompletionList(CompletionList {
            is_incomplete: true,
            items,
            apply_kind: None,
            item_defaults: None,
        }))
    }

    /// Complete the public methods of the class a cron job, a web API
    /// route's service, or a queue handler names, in its method attribute,
    /// of the block a layout's `<action>` is in, in its `method`, and of the
    /// class a layout's `helper` argument names, after its `::`.
    pub(crate) fn magento_xml_method_completion(
        &self,
        uri: &str,
        content: &str,
        position: Position,
    ) -> Option<CompletionResponse> {
        if !self.is_magento_project() {
            return None;
        }
        let kind = xml_kind(uri)?;
        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let TypingSite::Attribute {
            element,
            attribute,
            start,
        } = typing_site(content, cursor)?
        else {
            return None;
        };
        let (subject, start) = match (kind, element, attribute) {
            (XmlKind::Layout, "action", "method") => {
                let tag_at = content[..start].rfind('<')?;
                (layout_action_subject(content, tag_at)?, start)
            }
            (XmlKind::Layout, "argument" | "item", "helper") => {
                let (class, _) = content[start..cursor].split_once("::")?;
                (
                    class.trim().trim_start_matches('\\').to_string(),
                    start + class.len() + 2,
                )
            }
            _ => {
                let (class_attribute, method_attribute) = method_pair(kind, element)?;
                if attribute != method_attribute {
                    return None;
                }
                let class = tag_attribute(content, start, cursor, class_attribute)?;
                (class.trim().trim_start_matches('\\').to_string(), start)
            }
        };
        let class_loader = |name: Fqn<'_>| self.find_or_load_class(&name);
        let typed = content.get(start..cursor)?;
        let mut names: Vec<String> = Vec::new();
        for class in self.magento_subject_classes(&subject) {
            let Some(class) = self.find_or_load_class(&class) else {
                continue;
            };
            let merged = crate::virtual_members::resolve_class_fully_cached(
                &class,
                &class_loader,
                &self.resolved_class_cache,
            );
            names.extend(
                merged
                    .methods
                    .iter()
                    .filter(|method| {
                        method.visibility == Visibility::Public
                            && !method.name.starts_with("__")
                            && method
                                .name
                                .as_bytes()
                                .get(..typed.len())
                                .is_some_and(|head| head.eq_ignore_ascii_case(typed.as_bytes()))
                    })
                    .map(|method| method.name.to_string()),
            );
        }
        names.sort();
        names.dedup();
        crate::completion::string_keys::string_key_response(
            names,
            CompletionItemKind::Method,
            content,
            start,
            position,
        )
    }
}

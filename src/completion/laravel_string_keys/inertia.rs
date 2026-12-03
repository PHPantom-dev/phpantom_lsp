//! Inertia renders complete the outer prop keys from the page being rendered.

use super::*;
use crate::completion::source::helpers::trailing_class_name;
use crate::completion::source::string_argument::{
    StringArgumentPosition, string_argument_with_literal,
};

mod page;

impl Backend {
    /// Complete a quoted key directly inside the render's props array.
    pub(super) fn inertia_prop_completion(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let (quote, delimiter) = code.open_string?;
        let [.., call, array] = code.open_brackets.as_slice() else {
            return None;
        };
        let (callee, slot) = array_argument_at(content, array, call)?;
        if !matches!(
            slot,
            ArgumentSlot::Positional(1) | ArgumentSlot::Named("props")
        ) {
            return None;
        }
        let name = trailing_class_name(callee);
        if let Some(operator) = call.callee_operator {
            if !operator.is_static || !name.eq_ignore_ascii_case("render") {
                return None;
            }
            let receiver = &content[..operator.code_before];
            let written = trailing_class_name(receiver);
            let reference = semantic_class_reference(
                written,
                receiver.len() - written.len(),
                ctx.resolved_names.as_deref(),
            );
            resolve_known_class_reference(
                content,
                reference,
                "Inertia",
                &["Inertia"],
                false,
                None,
            )?;
        } else {
            let offset = callee.len() - name.len();
            if !name
                .trim_start_matches('\\')
                .eq_ignore_ascii_case("inertia")
                || callee[..offset].ends_with('$')
                || ctx.resolved_names.as_ref().is_some_and(|names| {
                    names.get(offset as u32).is_some_and(|resolved| {
                        !resolved.eq_ignore_ascii_case("inertia")
                            && (names.is_imported(offset as u32)
                                || self.has_indexed_function(resolved))
                    })
                })
            {
                return None;
            }
        }

        let cursor = crate::text_position::position_to_offset(content, position) as usize;
        let (argument, page_name) =
            string_argument_with_literal(content, cursor, code, call, "component")?;
        if !matches!(
            argument.position,
            StringArgumentPosition::ArrayKey | StringArgumentPosition::ArrayElement
        ) {
            return None;
        }
        let file = self.inertia_pages().page_file(&page_name)?;
        let extension = file.extension()?.to_str()?;
        let source = self.get_file_content_arc(&crate::util::path_to_uri(&file))?;
        let prefix = &content[quote + 1..cursor];
        let range = Range::new(
            crate::text_position::offset_to_position(content, quote + 1),
            crate::text_position::offset_to_position(content, argument.string_end),
        );
        let items: Vec<_> = page::prop_names(&source, extension, prefix)
            .into_iter()
            .filter(|name| !argument.used_keys.contains(name))
            .map(|label| CompletionItem {
                text_edit: Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: crate::text_scan::escape_literal_value(&label, delimiter),
                })),
                label,
                kind: Some(CompletionItemKind::Field),
                ..Default::default()
            })
            .collect();
        (!items.is_empty()).then_some(CompletionResponse::CompletionItemList(items))
    }
}

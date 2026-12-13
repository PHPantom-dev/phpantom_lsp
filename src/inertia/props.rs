//! Inertia renders complete the outer prop keys from the page being rendered.

use tower_lsp_server::gen_lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemTextEdit, CompletionResponse, Position,
    Range, TextEdit,
};

use crate::Backend;
use crate::completion::source::code_context::CodeContext;
use crate::completion::source::helpers::trailing_class_name;
use crate::completion::source::string_argument::{StringArgumentPosition, inspect_string_argument};
use crate::completion::string_keys::{ArgumentSlot, array_argument_at};
use crate::laravel::completion::string_keys::context::{
    resolve_known_class_reference, semantic_class_reference,
};
use crate::types::FileContext;

impl Backend {
    /// Complete a quoted key directly inside the props array of an Inertia
    /// render (`Inertia::render('Users/Show', ['|'])`, `inertia(…)`), from
    /// the props the rendered page declares.
    pub(crate) fn inertia_prop_completion(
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
            inspect_string_argument(content, cursor, code, call, Some("component"))?;
        let page_name = page_name?;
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
        let items: Vec<_> = super::component_props::prop_names(&source, extension, prefix)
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

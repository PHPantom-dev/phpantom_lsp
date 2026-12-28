//! Completion of the function or static method a string names where the
//! parameter it fills takes a callable: `usort($rows, 'by_|')`,
//! `array_map('App\Sorter::cr|', $rows)`.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::class_lookup::Fqn;
use crate::completion::source::string_call::StringCallContext;
use crate::text_position::offset_to_position;
use crate::types::FileContext;

impl Backend {
    /// The functions, or after a class name and `::` the static methods of
    /// the class, a callable string being typed can name.
    ///
    /// PHP reads a name in a string as fully qualified, so a function is
    /// offered by its full name, which replaces everything typed so far.
    pub(crate) fn callable_string_completion(
        &self,
        uri: &str,
        sc: &StringCallContext,
        content: &str,
        position: Position,
        ctx: &FileContext,
    ) -> Option<CompletionResponse> {
        let double_quoted = sc.quote_char == '"';
        // A backslash may be escaped in either kind of string, and must be
        // in a double-quoted one, where `\f` is a form feed.
        let typed = sc.partial.replace("\\\\", "\\");

        if let Some((class, method)) = typed.split_once("::") {
            let class = class.strip_prefix('\\').unwrap_or(class);
            if class.is_empty() || method.contains(|c: char| !(c.is_alphanumeric() || c == '_')) {
                return None;
            }
            let class = self.resolved_class_loader(ctx)(Fqn::new(class))?;
            let cursor = crate::text_position::position_to_offset(content, position);
            return self
                .string_static_method_name_completions(uri, content, ctx, cursor, class, method);
        }
        if typed.contains(|c: char| !(c.is_alphanumeric() || c == '_' || c == '\\')) {
            return None;
        }

        let leading_slash = typed.starts_with('\\');
        let (functions, is_incomplete) =
            self.build_function_completions(&typed, true, None, ctx, uri, position);
        if functions.is_empty() {
            return None;
        }
        let range = Range {
            start: offset_to_position(content, sc.string_content_start),
            end: position,
        };
        let items = functions
            .into_iter()
            .filter_map(|mut item| {
                let fqn = item.insert_text.take()?;
                let mut written = if leading_slash {
                    format!("\\{fqn}")
                } else {
                    fqn
                };
                if double_quoted {
                    written = written.replace('\\', "\\\\");
                }
                // The editor matches what is typed against the filter text,
                // so a name typed without its namespace finds the function
                // by its own name.
                item.filter_text = Some(if typed.contains('\\') {
                    written.clone()
                } else {
                    crate::util::short_name(&written).to_string()
                });
                item.text_edit = Some(CompletionItemTextEdit::TextEdit(TextEdit {
                    range,
                    new_text: written,
                }));
                Some(item)
            })
            .collect();
        Some(CompletionResponse::CompletionList(CompletionList {
            is_incomplete,
            items,
            apply_kind: None,
            item_defaults: None,
        }))
    }
}

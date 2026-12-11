//! Quick-fix for an `@method` tag that widens the method it redeclares:
//! remove the tag, so the inherited declaration answers instead.
//!
//! Offered on the `incompatible_method_tag` diagnostic when the inherited
//! return type is a subtype of the tag's, so removing the tag loses nothing
//! the inherited declaration does not already say.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::diagnostics::helpers::FileDiagnosticContext;
use crate::text_position::{byte_range_to_lsp_range, ranges_overlap};

impl Backend {
    pub(crate) fn collect_remove_incompatible_method_tag_actions(
        &self,
        uri: &str,
        content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        // The scan resolves every class in the file that carries tags.
        if !content.contains("@method") {
            return;
        }
        let Ok(doc_uri) = uri.parse::<Uri>() else {
            return;
        };

        let ctx = FileDiagnosticContext::gather(self, uri);
        for tag in self.incompatible_method_tags(&ctx, content) {
            let Some((from, to)) = tag.removal else {
                continue;
            };
            let Some(diagnostic) = self.incompatible_method_tag_diagnostic(uri, content, &tag)
            else {
                continue;
            };
            let range = diagnostic.range;
            // A bare cursor touching either end of the name is on it.
            let touches = if params.range.start == params.range.end {
                range.start <= params.range.start && params.range.start <= range.end
            } else {
                ranges_overlap(&range, &params.range)
            };
            if !touches {
                continue;
            }
            let name = &content[tag.name_offset..tag.name_offset + tag.name_len];
            let edit = TextEdit {
                range: byte_range_to_lsp_range(content, from, to),
                new_text: String::new(),
            };
            out.push(CodeActionResponse::CodeAction(CodeAction {
                title: format!("Remove @method tag for {name}()"),
                kind: Some(CodeActionKind::QuickFix),
                diagnostics: Some(vec![diagnostic]),
                edit: Some(super::single_file_edit(doc_uri.clone(), vec![edit])),
                command: None,
                is_preferred: Some(true),
                disabled: None,
                data: None,
                tags: None,
            }));
        }
    }
}

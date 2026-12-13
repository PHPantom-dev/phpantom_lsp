//! "Name the module after its folder" code action.
//!
//! A module of the project's own is named by its folder: `app/code/Acme/Shop`
//! is `Acme_Shop`.  When its `registration.php` or `module.xml` says
//! otherwise (see [`crate::magento::runtime_checks`]), this quickfix writes
//! the folder's name in both files.  It is offered on a `module.xml` that
//! disagrees with its `registration.php` too, since the folder's name
//! settles that disagreement.
//!
//! **Code action kind:** `quickfix`.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::magento::runtime_checks::{INVALID_MODULE_FOLDER_CODE, INVALID_MODULE_NAME_CODE};
use crate::text_position::ranges_overlap;

impl Backend {
    /// Offer to write the folder's name as the module's name, for the
    /// diagnostic the request overlaps.
    pub(crate) fn collect_fix_magento_module_name_actions(
        &self,
        uri: &str,
        _content: &str,
        params: &CodeActionParams,
        out: &mut Vec<CodeActionResponse>,
    ) {
        if !self.is_magento_project() {
            return;
        }
        let diagnostics: Vec<Diagnostic> = params
            .context
            .diagnostics
            .iter()
            .filter(|diagnostic| {
                matches!(&diagnostic.code, Some(Code::String(code))
                    if code == INVALID_MODULE_FOLDER_CODE || code == INVALID_MODULE_NAME_CODE)
                    && ranges_overlap(&diagnostic.range, &params.range)
            })
            .cloned()
            .collect();
        if diagnostics.is_empty() {
            return;
        }
        let Some(path) = crate::util::uri_to_path(uri) else {
            return;
        };
        let components = self.magento_components();
        let Some(module) = components.module_at(&path) else {
            return;
        };
        let Some(folder) = module.folder_name() else {
            return;
        };
        let mut edits = Vec::new();
        let files = [
            module.dir.join("registration.php"),
            module.dir.join("etc").join("module.xml"),
        ];
        for file in files {
            let Some(file_uri) = crate::util::path_to_url(&file) else {
                continue;
            };
            let Some(text) = self.content_at_path(&file) else {
                continue;
            };
            let site = if file.extension().is_some_and(|ext| ext == "php") {
                crate::magento::registered_module_names(&text)
                    .into_iter()
                    .next()
                    .map(|(name, start, end)| (name.to_string(), start, end))
            } else {
                crate::magento::runtime_checks::declared_module_name(&text)
            };
            let Some((name, start, end)) = site else {
                continue;
            };
            if name == folder {
                continue;
            }
            edits.push((
                file_uri,
                vec![TextEdit {
                    range: crate::text_position::byte_range_to_lsp_range(&text, start, end),
                    new_text: folder.clone(),
                }],
            ));
        }
        if edits.is_empty() {
            return;
        }
        out.push(CodeActionResponse::CodeAction(CodeAction {
            title: format!("Name the module '{folder}' after its folder"),
            kind: Some(CodeActionKind::QuickFix),
            diagnostics: Some(diagnostics),
            edit: Some(crate::code_actions::document_changes_edit([], edits)),
            command: None,
            is_preferred: Some(true),
            disabled: None,
            data: None,
            tags: None,
        }));
    }
}

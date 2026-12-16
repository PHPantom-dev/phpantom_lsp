//! A project opened in the editor with the caret marked in one of its
//! files, for the code-action suites that ask for an action there and
//! compare the files it changes.

use std::collections::BTreeMap;

use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

use super::{
    absolute_uri, apply_edits, code_action_params, edits_for_uri, offset_position, open_php,
};

/// Marks where the caret is in the text of a [`MarkedProject`]'s file.
pub const CARET: &str = "/*|*/";

pub struct MarkedProject {
    pub backend: Backend,
    /// The text of each file, by name, without the caret.
    pub files: BTreeMap<String, String>,
    /// The name of the file the caret is in.
    pub open: String,
    caret: Position,
    /// What the titles of the actions under test start with.
    prefix: &'static str,
}

impl MarkedProject {
    /// Open `files` in `backend`.  The one holding the [`CARET`] is where
    /// actions are asked for, and of those offered there only the ones
    /// whose title starts with `prefix` are looked at.
    pub async fn open(backend: Backend, prefix: &'static str, files: &[(&str, &str)]) -> Self {
        let mut written = BTreeMap::new();
        let mut open = None;
        for (name, marked) in files {
            let text = marked.replacen(CARET, "", 1);
            if let Some(at) = marked.find(CARET) {
                open = Some((name.to_string(), offset_position(&text, at)));
            }
            open_php(&backend, &absolute_uri(name), &text).await;
            written.insert(name.to_string(), text);
        }
        let (open, caret) = open.expect("a caret");
        Self {
            backend,
            files: written,
            open,
            caret,
            prefix,
        }
    }

    /// The actions offered at the caret in a request that carries
    /// `diagnostics`.
    pub fn actions(&self, diagnostics: Vec<Diagnostic>) -> Vec<CodeAction> {
        let uri = absolute_uri(&self.open);
        let range = Range::new(self.caret, self.caret);
        self.backend
            .handle_code_action(
                uri.as_str(),
                &self.files[&self.open],
                &code_action_params(uri.as_str(), range, diagnostics),
            )
            .into_iter()
            .filter_map(|action| match action {
                CodeActionResponse::CodeAction(action) if action.title.starts_with(self.prefix) => {
                    Some(action)
                }
                _ => None,
            })
            .collect()
    }

    /// The titles of the actions offered at the caret.
    pub fn titles(&self) -> Vec<String> {
        self.actions(Vec::new())
            .into_iter()
            .map(|action| action.title)
            .collect()
    }

    /// The edit `action` resolves to, if it resolves.
    pub fn resolve(&self, action: CodeAction) -> Option<WorkspaceEdit> {
        self.backend.resolve_code_action(action).0.edit
    }

    /// The files `edit` changes, with their new text.
    pub fn changed_files(&self, edit: &WorkspaceEdit) -> BTreeMap<String, String> {
        self.files
            .iter()
            .filter_map(|(name, text)| {
                let edits = edits_for_uri(edit, &absolute_uri(name));
                (!edits.is_empty()).then(|| (name.clone(), apply_edits(text, &edits)))
            })
            .collect()
    }
}

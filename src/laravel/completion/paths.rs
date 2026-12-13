//! Path-segment completion inside Laravel's path helpers.
//!
//! `base_path('|')`, `app_path('|')`, `config_path('|')`, `database_path('|')`,
//! `lang_path('|')`, `public_path('|')`, `resource_path('|')` and
//! `storage_path('|')` each anchor their argument to a conventional directory
//! under the project root, so the candidates for the segment being typed are
//! simply the entries of the directory the argument has reached so far.

use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;
use crate::completion::directory_entries::{
    DirectoryContext as PathHelperContext, entry_completion,
};
use crate::completion::source::code_context::CodeContext;
use crate::completion::source::helpers::split_trailing_ident;
use crate::laravel::virtual_members::{is_path_helper, path_helper_base};
use crate::text_position::position_to_offset;

/// Detect the cursor inside the first argument of a path helper call.
///
/// The argument must be a string literal the cursor sits in, and the call a
/// plain function call: `$disk->base_path('…')` and `Foo::app_path('…')` are
/// somebody else's methods that happen to share a name.
fn detect_context(
    backend: &Backend,
    content: &str,
    cursor_offset: usize,
    code: &CodeContext<'_>,
) -> Option<PathHelperContext> {
    let (quote_offset, _) = code.open_string?;

    // The innermost open bracket, so the literal has to sit in the argument
    // list itself: `base_path(['…'])` hands the helper an array, not a path.
    let paren = code.open_brackets.last().filter(|b| b.byte == b'(')?;
    if paren.commas != 0 || paren.callee_operator.is_some() || quote_offset < paren.offset {
        return None;
    }
    let (helper, before_helper) = split_trailing_ident(content[..paren.code_before].trim_end());
    if !is_path_helper(helper) {
        return None;
    }
    // `\base_path()` is the global helper written explicitly, but
    // `Acme\base_path()` is a namespaced function of somebody else's that
    // happens to end in the same word.
    if let Some(namespace) = before_helper.strip_suffix('\\')
        && namespace
            .as_bytes()
            .last()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        return None;
    }

    let root = backend.laravel_root()?;
    let base = path_helper_base(&root, helper)?;

    Some(PathHelperContext::new(
        &base,
        content.get(quote_offset + 1..cursor_offset)?,
        quote_offset + 1,
    ))
}

impl Backend {
    /// Try path-segment completion inside a Laravel path helper.
    pub(crate) fn try_path_helper_completion(
        &self,
        content: &str,
        position: Position,
        code: &CodeContext<'_>,
    ) -> Option<CompletionResponse> {
        let cursor_offset = position_to_offset(content, position) as usize;
        let ctx = detect_context(self, content, cursor_offset, code)?;
        entry_completion(&ctx, content, position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::completion::directory_entries::matching_entries;
    use crate::completion::source::code_context::code_context_at;
    use crate::text_position::offset_to_position;

    fn backend_rooted_at(root: &std::path::Path) -> Backend {
        Backend::new_test_with_workspace(root.to_path_buf(), Vec::new())
    }

    fn context_at(backend: &Backend, content: &str, marker: &str) -> Option<PathHelperContext> {
        let cursor = content.find(marker).unwrap() + marker.len();
        let code = code_context_at(content, cursor)?;
        detect_context(backend, content, cursor, &code)
    }

    #[test]
    fn detects_a_helper_argument_being_typed() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        let ctx = context_at(&backend, "<?php\nresource_path('views/wel", "views/wel")
            .expect("resource_path() names a directory");
        assert_eq!(ctx.directory, dir.path().join("resources").join("views"));
        assert_eq!(ctx.typed_directories, "views/");
        assert_eq!(ctx.prefix, "wel");
    }

    #[test]
    fn ignores_a_method_of_the_same_name() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        assert!(context_at(&backend, "<?php\n$app->base_path('rou", "rou").is_none());
        assert!(context_at(&backend, "<?php\nApp::base_path('rou", "rou").is_none());
    }

    #[test]
    fn ignores_a_namespaced_function_of_the_same_short_name() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        assert!(
            context_at(&backend, "<?php\nAcme\\base_path('rou", "rou").is_none(),
            "a namespaced function only shares the helper's last word"
        );
        assert!(
            context_at(&backend, "<?php\n\\base_path('rou", "rou").is_some(),
            "a root-namespaced call is the helper itself"
        );
    }

    #[test]
    fn ignores_an_argument_nested_in_an_array() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        assert!(
            context_at(&backend, "<?php\nbase_path(['rou", "rou").is_none(),
            "an array argument names no path"
        );
    }

    #[test]
    fn ignores_a_function_that_is_not_a_path_helper() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        assert!(context_at(&backend, "<?php\nsprintf('rou", "rou").is_none());
        assert!(
            context_at(&backend, "<?php\nview_path('rou", "rou").is_none(),
            "a name shaped like a helper is still not one of them"
        );
    }

    #[test]
    fn a_directory_that_is_not_there_offers_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        let content = "<?php\nresource_path('nowhere/wel');\n";
        let cursor = content.find("nowhere/wel").unwrap() + "nowhere/wel".len();
        let code = code_context_at(content, cursor).unwrap();
        let ctx = detect_context(&backend, content, cursor, &code)
            .expect("the call is still a path helper");
        assert_eq!(matching_entries(&ctx).0.len(), 0);

        assert!(
            backend
                .try_path_helper_completion(content, offset_to_position(content, cursor), &code)
                .is_none(),
            "an unreadable directory offers nothing rather than an empty list"
        );
    }

    #[test]
    fn ignores_later_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let backend = backend_rooted_at(dir.path());

        assert!(
            context_at(&backend, "<?php\nbase_path('a', 'b", "'a', 'b").is_none(),
            "only the first argument is a path"
        );
    }

    #[test]
    fn lists_directories_before_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("app/Models")).unwrap();
        std::fs::write(dir.path().join("app/Model.php"), "<?php").unwrap();
        let backend = backend_rooted_at(dir.path());

        let ctx = context_at(&backend, "<?php\napp_path('Mo", "Mo").unwrap();
        let (entries, truncated) = matching_entries(&ctx);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, vec!["Models", "Model.php"]);
        assert!(entries[0].is_directory);
        assert!(!truncated, "two entries are well under the cap");
    }

    #[test]
    fn offers_directory_entries_as_completions() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("resources/views")).unwrap();
        std::fs::write(
            dir.path().join("resources/views/welcome.blade.php"),
            "hello",
        )
        .unwrap();
        let backend = backend_rooted_at(dir.path());

        let content = "<?php\nresource_path('views/wel');\n";
        let cursor = content.find("views/wel").unwrap() + "views/wel".len();
        let position = offset_to_position(content, cursor);
        let code = code_context_at(content, cursor).unwrap();
        let response = backend
            .try_path_helper_completion(content, position, &code)
            .expect("the views directory has a matching entry");

        let CompletionResponse::CompletionList(list) = response else {
            panic!("expected a completion list");
        };
        assert!(!list.is_incomplete);
        let items = list.items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "welcome.blade.php");
        let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[0].text_edit else {
            panic!("expected a text edit");
        };
        assert_eq!(
            edit.new_text, "views/welcome.blade.php",
            "the edit replaces the whole literal, segments included"
        );
    }
}

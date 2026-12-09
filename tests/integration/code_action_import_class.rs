//! Integration tests for the "Import class" code action.
//!
//! These exercise the full pipeline: parse a file that names a class no
//! import, namespace, or local declaration resolves, register a candidate
//! by parsing the file that declares it, request code actions on the
//! name, and verify the offered import and its edit.

use crate::common::{
    code_actions_via_server, create_test_backend, extract_edits, find_action, get_code_actions_at,
    get_code_actions_in_range, open_php,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const REQUEST_URI: &str = "file:///vendor/laravel/framework/src/Illuminate/Http/Request.php";
const CARBON_URI: &str = "file:///vendor/nesbot/carbon/src/Carbon/Carbon.php";

/// Make `Illuminate\Http\Request` an import candidate.
fn declare_request(backend: &Backend) {
    backend.update_ast(
        REQUEST_URI,
        "<?php\nnamespace Illuminate\\Http;\n\nclass Request {}\n",
    );
}

/// Make `Carbon\Carbon` an import candidate.
fn declare_carbon(backend: &Backend) {
    backend.update_ast(CARBON_URI, "<?php\nnamespace Carbon;\n\nclass Carbon {}\n");
}

fn range(line: u32, start: u32, end: u32) -> Range {
    Range::new(Position::new(line, start), Position::new(line, end))
}

fn titles(actions: &[CodeActionResponse]) -> Vec<String> {
    actions
        .iter()
        .map(|a| match a {
            CodeActionResponse::CodeAction(ca) => ca.title.clone(),
            CodeActionResponse::Command(c) => c.title.clone(),
        })
        .collect()
}

/// The titles of the "Import class" actions offered, leaving out the
/// "Import class … and shorten usages" rewrite of a qualified name.
fn import_titles(actions: &[CodeActionResponse]) -> Vec<String> {
    titles(actions)
        .into_iter()
        .filter(|t| t.starts_with("Import `"))
        .collect()
}

#[test]
fn import_action_offered_for_unresolved_class() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(3, 4, 11));
    assert!(
        find_action(&actions, "Import `Illuminate\\Http\\Request`").is_some(),
        "expected an import action for Illuminate\\Http\\Request, got: {:?}",
        titles(&actions)
    );
}

#[test]
fn import_action_offered_for_unresolved_attribute() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///vendor/acme/src/AsEventListener.php",
        "<?php\nnamespace Acme\\Event;\n\n#[\\Attribute]\nclass AsEventListener {}\n",
    );
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nclass Demo {\n    #[AsEventListener(identifier: 'test')]\n    public function handle(): void {}\n}\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(4, 6, 21));
    assert!(
        find_action(&actions, "Import `Acme\\Event\\AsEventListener`").is_some(),
        "expected an import action for Acme\\Event\\AsEventListener, got: {:?}",
        titles(&actions)
    );
}

/// A normal-mode cursor sends a point range; the first character of the
/// name counts as inside it.
#[test]
fn import_action_offered_for_point_request_at_first_character() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_at(&backend, uri, content, 3, 4);
    assert!(
        find_action(&actions, "Import `Illuminate\\Http\\Request`").is_some(),
        "got: {:?}",
        titles(&actions)
    );
}

#[test]
fn import_action_offered_for_static_point_request_at_first_character() {
    let backend = create_test_backend();
    declare_carbon(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nCarbon::now();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_at(&backend, uri, content, 3, 0);
    assert!(
        find_action(&actions, "Import `Carbon\\Carbon`").is_some(),
        "got: {:?}",
        titles(&actions)
    );
}

/// The bulk import appears wherever the single one does, the first
/// character of a name included.
#[test]
fn import_all_offered_for_point_request_at_first_character() {
    let backend = create_test_backend();
    declare_request(&backend);
    declare_carbon(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nnew Request();\nCarbon::now();\n";
    backend.update_ast(uri, content);

    for (line, character) in [(3, 4), (4, 0)] {
        let actions = get_code_actions_at(&backend, uri, content, line, character);
        assert!(
            find_action(&actions, "Import all missing classes").is_some(),
            "at {line}:{character}, got: {:?}",
            titles(&actions)
        );
    }
}

#[test]
fn no_import_action_when_already_imported() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nuse Illuminate\\Http\\Request;\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(5, 4, 11));
    assert!(
        import_titles(&actions).is_empty(),
        "should not offer import when already imported, got: {:?}",
        import_titles(&actions)
    );
}

#[test]
fn no_import_action_for_fqn_reference() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nnew \\Illuminate\\Http\\Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(3, 5, 35));
    assert!(
        import_titles(&actions).is_empty(),
        "should not offer import for FQN reference, got: {:?}",
        import_titles(&actions)
    );
}

#[test]
fn import_action_inserts_use_statement() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(3, 4, 11));
    let action = find_action(&actions, "Import `Illuminate\\Http\\Request`")
        .expect("expected import action");

    let edits = extract_edits(action);
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].new_text, "\nuse Illuminate\\Http\\Request;\n");
}

/// A block that closes on its `namespace` line has no line after it that
/// is still inside it, so the import goes straight after the brace.
#[test]
fn import_action_writes_the_use_inside_a_namespace_block_written_on_one_line() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App { function a(Request $r) {} }\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(1, 27, 34));
    let action = find_action(&actions, "Import `Illuminate\\Http\\Request`")
        .expect("expected import action");

    assert_eq!(
        crate::common::apply_edits(content, &extract_edits(action)),
        "<?php\nnamespace App { use Illuminate\\Http\\Request; function a(Request $r) {} }\n"
    );
}

/// The `use` goes after the brace, not between the name and the brace,
/// when the brace is written on a line of its own.
#[test]
fn import_action_writes_the_use_after_a_brace_on_its_own_line() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App\n{\n    function a(Request $r) {}\n}\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(3, 15, 22));
    let action = find_action(&actions, "Import `Illuminate\\Http\\Request`")
        .expect("expected import action");

    assert_eq!(
        crate::common::apply_edits(content, &extract_edits(action)),
        concat!(
            "<?php\n",
            "namespace App\n",
            "{\n",
            "\n",
            "    use Illuminate\\Http\\Request;\n",
            "    function a(Request $r) {}\n",
            "}\n",
        )
    );
}

/// A different class already imported under the same short name blocks
/// the import.
#[test]
fn import_skips_conflict_with_existing_import() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\nnamespace App;\n\nuse Symfony\\Component\\HttpFoundation\\Request;\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(5, 4, 11));
    assert!(
        find_action(&actions, "Import `Illuminate\\Http\\Request`").is_none(),
        "should not offer conflicting import, got: {:?}",
        titles(&actions)
    );
}

// ── Files without a namespace ────────────────────────────────────────

#[test]
fn import_action_offered_in_no_namespace_file_for_new_expression() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(2, 4, 11));
    assert!(
        find_action(&actions, "Import `Illuminate\\Http\\Request`").is_some(),
        "expected an import action in a no-namespace file, got: {:?}",
        titles(&actions)
    );
}

/// Reproduces issue #59: a static call on an unimported class in a file
/// without a namespace.
#[test]
fn import_action_offered_in_no_namespace_file_for_static_call() {
    let backend = create_test_backend();
    declare_carbon(&backend);
    let uri = "file:///test.php";
    let content = "<?php\n\nfunction () {\n    return Carbon::now();\n};\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(3, 11, 17));
    assert!(
        find_action(&actions, "Import `Carbon\\Carbon`").is_some(),
        "expected an import action for Carbon\\Carbon in a no-namespace file, got: {:?}",
        titles(&actions)
    );
}

#[test]
fn import_action_inserts_use_after_php_open_in_no_namespace_file() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = "<?php\n\nnew Request();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(2, 4, 11));
    let action = find_action(&actions, "Import `Illuminate\\Http\\Request`")
        .expect("expected import action");

    let edits = extract_edits(action);
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].new_text, "use Illuminate\\Http\\Request;\n");
    // After `<?php` (line 1), not at line 0.
    assert_eq!(edits[0].range.start.line, 1);
}

#[test]
fn no_import_action_for_known_global_class_in_no_namespace_file() {
    let backend = create_test_backend();
    backend.update_ast("file:///dep.php", "<?php\nclass Helper {}\n");
    let uri = "file:///test.php";
    let content = "<?php\n\nnew Helper();\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(2, 4, 10));
    assert!(
        import_titles(&actions).is_empty(),
        "should not offer import for a known global class, got: {:?}",
        import_titles(&actions)
    );
}

/// Reproduces issue #59: a parsed `Carbon\Carbon` must not satisfy the
/// global-scope lookup for the bare name `Carbon`, or the import is never
/// offered because the name looks resolved.
#[test]
fn import_action_offered_when_namespaced_class_in_uri_classes_index() {
    let backend = create_test_backend();
    declare_carbon(&backend);
    let uri = "file:///test.php";
    let content = "<?php\n\nfunction () {\n    return Carbon::now();\n};\n";
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(3, 11, 17));
    assert!(
        find_action(&actions, "Import `Carbon\\Carbon`").is_some(),
        "expected an import action for Carbon\\Carbon, got: {:?}",
        titles(&actions)
    );
}

// ── Through the server request ──────────────────────────────────────────────

/// The same import action, asked for the way an editor asks: a
/// `textDocument/codeAction` request against an open document, so the
/// server fetches the content itself instead of the test handing it over.
#[tokio::test]
async fn import_action_offered_through_a_code_action_request() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, "<?php\nnamespace App;\n\nnew Request();\n").await;

    let actions = code_actions_via_server(&backend, &uri, range(3, 4, 11))
        .await
        .expect("the request must be answered with actions");
    assert!(
        find_action(&actions, "Import `Illuminate\\Http\\Request`").is_some(),
        "expected an import action for Illuminate\\Http\\Request, got: {:?}",
        titles(&actions)
    );
}

/// A request that no collector has anything to say about is answered with
/// no response at all, not an empty list.
#[tokio::test]
async fn a_request_with_nothing_to_offer_is_answered_with_nothing() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///nothing.php").unwrap();
    open_php(&backend, &uri, "<?php\n\necho 'hello';\n").await;

    let actions = code_actions_via_server(&backend, &uri, range(2, 0, 13)).await;
    assert!(
        actions.is_none(),
        "expected no response, got: {:?}",
        actions.map(|a| titles(&a))
    );
}

// ── Several namespace blocks ────────────────────────────────────────────────

/// An import in one `namespace` block does not reach another, so a name
/// written in the second block is still offered an import, which goes into
/// that block's own `use` list.
#[test]
fn import_action_offered_when_only_another_namespace_block_imports_the_name() {
    let backend = create_test_backend();
    declare_request(&backend);
    let uri = "file:///test.php";
    let content = concat!(
        "<?php\n",
        "namespace A {\n",
        "    use Illuminate\\Http\\Request;\n",
        "    function a(Request $r) {}\n",
        "}\n",
        "namespace B {\n",
        "    use Carbon\\Carbon;\n",
        "    function b(Request $r) {}\n",
        "}\n",
    );
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(7, 15, 22));
    let action = find_action(&actions, "Import `Illuminate\\Http\\Request`")
        .expect("expected an import action in block B");
    let edits = extract_edits(action);
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].new_text, "    use Illuminate\\Http\\Request;\n");
    assert_eq!(
        edits[0].range.start.line, 7,
        "the import belongs in block B's use list, after its Carbon import"
    );
}

/// "Import all missing classes" adds each block's imports to that block.
#[test]
fn import_all_places_each_import_in_its_own_namespace_block() {
    let backend = create_test_backend();
    declare_request(&backend);
    declare_carbon(&backend);
    let uri = "file:///test.php";
    let content = concat!(
        "<?php\n",
        "namespace A {\n",
        "    function a(Request $r, Carbon $c) {}\n",
        "}\n",
        "namespace B {\n",
        "    use Illuminate\\Http\\Request;\n",
        "    function b(Request $r, Carbon $c) {}\n",
        "}\n",
    );
    backend.update_ast(uri, content);

    let actions = get_code_actions_in_range(&backend, uri, content, range(2, 15, 22));
    let action = find_action(&actions, "Import all missing classes")
        .expect("expected the bulk import action");
    // Picking a candidate can be ambiguous, so an automatic organize pass
    // must not run it.
    assert_eq!(
        action.kind,
        Some(CodeActionKind::new("source.addMissingImports"))
    );
    let resolved = crate::common::resolve_action(&backend, uri, content, action);
    let result = crate::common::apply_edits(content, &extract_edits(&resolved));

    let block_b_start = result.find("namespace B").unwrap();
    let (block_a, block_b) = result.split_at(block_b_start);
    assert!(
        block_a.contains("use Carbon\\Carbon;\n")
            && block_a.contains("use Illuminate\\Http\\Request;\n"),
        "block A should import both classes:\n{result}"
    );
    assert!(
        block_b.contains("use Carbon\\Carbon;\n"),
        "block B should import Carbon:\n{result}"
    );
    assert_eq!(
        block_b.matches("Illuminate\\Http\\Request").count(),
        1,
        "block B already imports Request:\n{result}"
    );
}

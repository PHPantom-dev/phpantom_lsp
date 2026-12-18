//! Integration tests for the "Remove unused member" quick fix of PHPStan's
//! `property.unused`, `method.unused` and `classConstant.unused`.

use crate::common::{
    apply_edits, create_test_backend, extract_edits, find_action_containing, find_actions,
    get_code_actions_at, inject_phpstan_diag, resolve_action,
};
use tower_lsp_server::gen_lsp_types::*;

/// Report `message` under `identifier` on `line`, then apply the action
/// titled `title` offered with the cursor at the start of that line, or
/// `None` when it is not offered.
fn fix(content: &str, line: u32, identifier: &str, message: &str, title: &str) -> Option<String> {
    let backend = create_test_backend();
    let uri = "file:///Invoice.php";
    backend.update_ast(uri, content);
    inject_phpstan_diag(&backend, uri, line, message, identifier);
    let actions = get_code_actions_at(&backend, uri, content, line, 0);
    let action = find_action_containing(&actions, title)?;
    assert_eq!(action.kind, Some(CodeActionKind::QuickFix));
    assert!(action.edit.is_none(), "the edit is computed on resolve");
    let resolved = resolve_action(&backend, uri, content, action);
    Some(apply_edits(content, &extract_edits(&resolved)))
}

#[test]
fn removes_an_unused_method_with_its_docblock() {
    let php = r#"<?php
namespace App;

final class Invoice
{
    public function total(): int
    {
        return 1;
    }

    /**
     * Old helper.
     */
    #[\Deprecated]
    private static function recalculate(): void
    {
    }
}
"#;
    assert_eq!(
        fix(
            php,
            13,
            "method.unused",
            "Static method App\\Invoice::recalculate() is unused.",
            "Remove unused method Invoice::recalculate()",
        )
        .unwrap(),
        r#"<?php
namespace App;

final class Invoice
{
    public function total(): int
    {
        return 1;
    }
}
"#
    );
}

#[test]
fn removes_an_unused_property_and_constant() {
    let php = r#"<?php
final class Invoice
{
    private const LEGACY = 'x';
    private $legacyNumber;
    public int $total = 0;
}
"#;
    assert_eq!(
        fix(
            php,
            3,
            "classConstant.unused",
            "Constant Invoice::LEGACY is unused.\nSee: https://phpstan.org/developing-extensions/always-used-class-constants",
            "Remove unused constant Invoice::LEGACY",
        )
        .unwrap(),
        "<?php\nfinal class Invoice\n{\n    private $legacyNumber;\n    public int $total = 0;\n}\n"
    );
    assert_eq!(
        fix(
            php,
            4,
            "property.unused",
            "Property Invoice::$legacyNumber is unused.\nSee: https://phpstan.org/developing-extensions/always-read-written-properties",
            "Remove unused property Invoice::$legacyNumber",
        )
        .unwrap(),
        "<?php\nfinal class Invoice\n{\n    private const LEGACY = 'x';\n    public int $total = 0;\n}\n"
    );
}

#[test]
fn not_offered_for_a_promoted_property() {
    let php = r#"<?php
final class Invoice
{
    public function __construct(
        private int $id,
    ) {}
}
"#;
    assert!(
        fix(
            php,
            4,
            "property.unused",
            "Property Invoice::$id is unused.",
            "Remove unused property",
        )
        .is_none()
    );
}

#[test]
fn not_offered_once_the_member_is_gone() {
    let php = r#"<?php
final class Invoice
{
    private function renamed(): void {}
}
"#;
    assert!(
        fix(
            php,
            3,
            "method.unused",
            "Method Invoice::recalculate() is unused.",
            "Remove unused method",
        )
        .is_none()
    );
}

/// When the native unused-member diagnostic reports the same member, its
/// own quick fix is the one offered, not a second copy.
#[test]
fn left_to_the_native_quick_fix_when_both_report_the_member() {
    let php = r#"<?php
final class Invoice
{
    private function recalculate(): void {}
}
"#;
    let backend = create_test_backend();
    let uri = "file:///Invoice.php";
    backend.update_ast(uri, php);
    inject_phpstan_diag(
        &backend,
        uri,
        3,
        "Method Invoice::recalculate() is unused.",
        "method.unused",
    );
    let native = Diagnostic {
        range: Range::new(Position::new(3, 21), Position::new(3, 32)),
        code: Some(Code::String("unused_method".to_string())),
        source: Some("phpantom".to_string()),
        message: "Unused method Invoice::recalculate()".to_string().into(),
        ..Default::default()
    };
    let params = CodeActionParams {
        text_document: TextDocumentIdentifier {
            uri: uri.parse().unwrap(),
        },
        range: Range::new(Position::new(3, 24), Position::new(3, 24)),
        context: CodeActionContext {
            diagnostics: vec![native],
            only: None,
            trigger_kind: None,
        },
        work_done_progress_params: WorkDoneProgressParams::default(),
        partial_result_params: PartialResultParams::default(),
    };
    let actions = backend.handle_code_action(uri, php, &params);
    let removals = find_actions(&actions, "Remove unused method Invoice::recalculate()");
    assert_eq!(removals.len(), 1, "{removals:#?}");
    assert!(
        removals[0].edit.is_some(),
        "the native fix carries its edit"
    );
}

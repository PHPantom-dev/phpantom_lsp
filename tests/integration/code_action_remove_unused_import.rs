//! Integration tests for the "Remove unused import" code actions.
//!
//! These exercise the full pipeline: parse a file, request code actions on
//! an import line, and verify which removal actions are offered and what
//! the bulk action's edit does to the file once resolved.
use crate::common::message_text;

use crate::common::{
    absolute_uri, apply_edits, code_actions_via_server, create_psr4_workspace, create_test_backend,
    extract_edits, find_action, get_code_actions_at, get_code_actions_in_range,
    initialize_with_options, open_php, resolve_action,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const URI: &str = "file:///test.php";
const SINGLE: &str = "Remove unused import";
const BULK: &str = "Remove all unused imports";

/// Parse `content` and request code actions at `(line, character)`.
fn actions_at(
    backend: &Backend,
    content: &str,
    line: u32,
    character: u32,
) -> Vec<CodeActionResponse> {
    backend.update_ast(URI, content);
    get_code_actions_at(backend, URI, content, line, character)
}

/// Resolve the bulk action offered at `(line, character)` and apply its edits.
fn apply_bulk_remove(content: &str, line: u32, character: u32) -> String {
    let backend = create_test_backend();
    let actions = actions_at(&backend, content, line, character);
    let bulk = find_action(&actions, BULK).expect("should offer bulk remove");
    let resolved = resolve_action(&backend, URI, content, bulk);
    apply_edits(content, &extract_edits(&resolved))
}

#[test]
fn remove_action_offered_for_unused_import() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\nuse Baz\\Qux;\n\nclass Test extends Qux {}\n";
    let actions = actions_at(&backend, content, 1, 4);
    assert!(
        find_action(&actions, SINGLE).is_some(),
        "should offer 'Remove unused import' action"
    );
}

#[test]
fn no_remove_action_for_used_import() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\n\nclass Test extends Bar {}\n";
    let actions = actions_at(&backend, content, 1, 4);
    assert!(
        find_action(&actions, SINGLE).is_none(),
        "should NOT offer remove action for used import"
    );
}

#[test]
fn bulk_remove_offered_when_multiple_unused() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\nuse Baz\\Qux;\n";
    let actions = actions_at(&backend, content, 1, 4);
    assert!(
        find_action(&actions, BULK).is_some(),
        "should offer 'Remove all unused imports' when multiple unused"
    );
}

#[test]
fn bulk_remove_offered_for_single_unused_import() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\n\nclass Test {}\n";
    let actions = actions_at(&backend, content, 1, 4);
    assert!(
        find_action(&actions, BULK).is_some(),
        "should offer 'Remove all unused imports' even for a single unused import"
    );
}

#[test]
fn bulk_remove_not_offered_when_cursor_outside_import_block() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\n\nclass Test {}\n";
    // Cursor on the `class Test` line, not on a `use` line.
    let actions = actions_at(&backend, content, 3, 0);
    assert!(
        find_action(&actions, BULK).is_none(),
        "should NOT offer bulk remove when cursor is not on a use line"
    );
    assert!(
        find_action(&actions, SINGLE).is_none(),
        "should NOT offer single remove when cursor is not on the unused import"
    );
}

#[test]
fn bulk_remove_offered_for_a_whole_document_request() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\n\nclass Test {}\n";
    backend.update_ast(URI, content);
    // `editor.codeActionsOnSave` sends the whole document as the range.
    let range = Range::new(Position::new(0, 0), Position::new(4, 0));
    let actions = get_code_actions_in_range(&backend, URI, content, range);
    assert!(
        find_action(&actions, BULK).is_some(),
        "should offer bulk remove for a range spanning the imports"
    );
}

#[test]
fn bulk_remove_offered_when_cursor_on_used_import() {
    let backend = create_test_backend();
    let content = "<?php\nuse Foo\\Bar;\nuse Baz\\Qux;\n\nclass Test extends Qux {}\n";
    // Cursor on the used import (Baz\Qux), not the unused one.
    let actions = actions_at(&backend, content, 2, 4);
    assert!(
        find_action(&actions, BULK).is_some(),
        "should offer bulk remove when cursor is on any use line"
    );
}

#[test]
fn bulk_remove_deletes_both_widely_separated_unused_imports() {
    let backend = create_test_backend();
    let content = "\
<?php

use App\\UnusedA;
use App\\UsedB;

class Foo extends UsedB
{
    public function bar(): void
    {
        // some code
    }
}

use App\\UnusedC;
";
    let actions = actions_at(&backend, content, 2, 4);
    let bulk = find_action(&actions, BULK).expect("should offer bulk remove");

    // Phase 1: no edit, has data.
    assert!(bulk.edit.is_none(), "Phase 1 should not have an edit");
    assert!(bulk.data.is_some(), "Phase 1 should have data");

    // Phase 2: resolve.
    let resolved = resolve_action(&backend, URI, content, bulk);
    let edits = extract_edits(&resolved);
    assert!(
        edits.len() >= 2,
        "should delete both unused imports, got {} edits",
        edits.len()
    );
}

#[test]
fn bulk_remove_in_braced_namespace_with_class_bodies_between() {
    let content = "\
<?php
use App\\UnusedAlpha;
use App\\UsedBravo;
use App\\UnusedCharlie;

class Demo extends UsedBravo
{
    public function method(): void
    {
    }
}
";
    let result = apply_bulk_remove(content, 1, 4);
    assert!(
        !result.contains("UnusedAlpha"),
        "UnusedAlpha should be removed:\n{result}"
    );
    assert!(
        !result.contains("UnusedCharlie"),
        "UnusedCharlie should be removed:\n{result}"
    );
    assert!(
        result.contains("UsedBravo"),
        "UsedBravo should be kept:\n{result}"
    );
}

#[test]
fn bulk_remove_consumes_separator_when_import_block_becomes_empty() {
    let content = "<?php\nuse Foo\\Bar;\nuse Baz\\Qux;\n\nclass Test {}\n";
    assert_eq!(apply_bulk_remove(content, 1, 4), "<?php\nclass Test {}\n");
}

#[test]
fn bulk_remove_collapses_gap_when_unused_import_is_between_used_ones() {
    let content = "<?php\nuse Foo\\Bar;\nuse Baz\\Qux;\n\nuse Quux\\Quuz;\n\nclass Test extends Bar\n{\n    public function make(): Quuz\n    {\n        return new Quuz();\n    }\n}\n";
    assert_eq!(
        apply_bulk_remove(content, 2, 4),
        "<?php\nuse Foo\\Bar;\nuse Quux\\Quuz;\n\nclass Test extends Bar\n{\n    public function make(): Quuz\n    {\n        return new Quuz();\n    }\n}\n"
    );
}

/// Each `namespace` block's imports are checked against the references in
/// that block, so an import used only by another block is still unused.
#[test]
fn an_import_used_only_in_another_namespace_block_is_unused() {
    let backend = create_test_backend();
    let content = concat!(
        "<?php\n",
        "namespace A {\n",
        "    use X\\Foo;\n",
        "}\n",
        "namespace B {\n",
        "    use X\\Foo;\n",
        "    function b(Foo $f) {}\n",
        "}\n",
    );
    backend.update_ast(URI, content);

    let mut diags = Vec::new();
    backend.collect_unused_import_diagnostics(URI, content, &mut diags);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [2], "only block A's import is unused: {diags:?}");
}

/// PHP looks class and function imports up without regard to case, so a
/// reference in another spelling uses the import.  Constants keep theirs.
#[test]
fn an_import_used_in_another_letter_case_is_used() {
    let content = r#"<?php
namespace App;

use Lib\Gadget;
use Lib\Widget;
use Lib\Unused;
use function Lib\buildAll;
use const Lib\LIMIT;

class Shop
{
    public function run(): void
    {
        new gadget();
        WIDGET::make();
        buildall();
        echo limit;
    }
}
"#;
    let backend = create_test_backend();
    backend.update_ast(URI, content);

    let mut diags = Vec::new();
    backend.collect_unused_import_diagnostics(URI, content, &mut diags);
    let mut messages: Vec<String> = diags
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    messages.sort();
    assert_eq!(
        messages,
        ["Unused import Lib\\LIMIT", "Unused import Lib\\Unused"]
    );
}

/// The docblock of a class that is named after an apostrophe on the same
/// line still references it.
#[test]
fn an_import_used_by_an_inline_see_after_an_apostrophe_is_used() {
    let content = r#"<?php
namespace App;

use Lib\Gadget;

/** It's a {@see Gadget} in disguise. */
class Shop {}
"#;
    let backend = create_test_backend();
    backend.update_ast(URI, content);

    let mut diags = Vec::new();
    backend.collect_unused_import_diagnostics(URI, content, &mut diags);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A call whose `)` has not been typed yet still uses the imports it names,
/// and so does the rest of the class it is in.
#[test]
fn an_import_used_by_a_call_missing_its_closing_paren_is_used() {
    let content = r#"<?php
namespace App;

use Lib\Gadget;
use Lib\Unused;
use Lib\Widget;

class Shop {
    public function make() {
        $w = new Widget(
    }

    public function gadget(): Gadget {}
}
"#;
    assert_eq!(unused_imports(content), ["Unused import Lib\\Unused"]);
}

/// A statement the end of the file cuts off, still missing its `)` and
/// `;`, uses the imports it names.
#[test]
fn an_import_used_by_a_call_at_the_end_of_the_file_missing_its_closing_paren_is_used() {
    let content = r#"<?php
namespace App;

use App\Http\Controllers\HomeController;
use App\Http\Controllers\Unused;

Route::get('/', [HomeController::class, 'index']
"#;
    assert_eq!(
        unused_imports(content),
        ["Unused import App\\Http\\Controllers\\Unused"]
    );
}

/// A call cut off right after its `(`, with or without a newline after
/// it, uses the imports it names.
#[test]
fn an_import_used_by_an_empty_call_at_the_end_of_the_file_is_used() {
    let head =
        "<?php\nnamespace App;\n\nuse App\\Services\\Mailer;\nuse App\\Services\\Unused;\n\n";
    for last in ["$mailer = new Mailer(\n", "$mailer = new Mailer("] {
        assert_eq!(
            unused_imports(&format!("{head}{last}")),
            ["Unused import App\\Services\\Unused"],
            "{last:?}"
        );
    }
}

/// A `::` access cut off before its member, on its own or inside a call,
/// uses the import it names.
#[test]
fn an_import_used_by_a_static_access_at_the_end_of_the_file_is_used() {
    let head =
        "<?php\nnamespace App;\n\nuse App\\Services\\Mailer;\nuse App\\Services\\Unused;\n\n";
    for last in [
        "$mailer = Mailer::\n",
        "$mailer = Mailer::",
        "foo(Mailer::\n",
        "foo(Mailer::",
    ] {
        assert_eq!(
            unused_imports(&format!("{head}{last}")),
            ["Unused import App\\Services\\Unused"],
            "{last:?}"
        );
    }
}

const CONTROLLER: &str = "<?php
namespace App\\Http;

use App\\Requests\\Another;
use App\\Requests\\StoreOrder;

class OrderController
{
    public function store(StoreOrder $order): void
    {
    }
}
";

fn whole(content: &str) -> Range {
    Range::new(
        Position::new(0, 0),
        Position::new(content.lines().count() as u32, 0),
    )
}

/// The request an editor sends to organize the imports on save.
async fn organize(backend: &Backend, uri: &Uri, content: &str) -> Vec<CodeAction> {
    let offered = backend
        .code_action(CodeActionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            range: whole(content),
            context: CodeActionContext {
                diagnostics: Vec::new(),
                only: Some(vec![CodeActionKind::SourceOrganizeImports]),
                trigger_kind: None,
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await
        .unwrap();
    offered
        .unwrap_or_default()
        .into_iter()
        .filter_map(|action| match action {
            CodeActionResponse::CodeAction(action) => Some(action),
            CodeActionResponse::Command(_) => None,
        })
        .collect()
}

fn titles(actions: &[CodeAction]) -> Vec<&str> {
    actions.iter().map(|action| action.title.as_str()).collect()
}

/// `content` after `action`, or `None` when it changes nothing.
fn applied(backend: &Backend, action: &CodeAction, content: &str) -> Option<String> {
    let (resolved, _) = backend.resolve_code_action(action.clone());
    resolved.edit.as_ref()?;
    Some(apply_edits(content, &extract_edits(&resolved)))
}

/// Replace the buffer of an open file without parsing it, as when a request
/// arrives right behind an edit.
fn edit_without_parsing(backend: &Backend, uri: &Uri, text: &str) {
    backend
        .open_files()
        .write()
        .insert(uri.to_string(), std::sync::Arc::new(text.to_string()));
}

/// The request on save arrives before the parse of the edit it has to see,
/// here one that leaves the text as long as it was.
#[tokio::test]
async fn organizing_imports_sees_the_edit_right_before_it() {
    let edited = CONTROLLER.replace("(StoreOrder $order)", "(Another    $order)");
    assert_eq!(edited.len(), CONTROLLER.len());
    let backend = create_test_backend();
    let uri = absolute_uri("OrderController.php");
    open_php(&backend, &uri, CONTROLLER).await;
    let before = organize(&backend, &uri, CONTROLLER).await;
    assert_eq!(titles(&before), [BULK]);

    edit_without_parsing(&backend, &uri, &edited);
    let kept = edited.replace("use App\\Requests\\StoreOrder;\n", "");
    let after = organize(&backend, &uri, &edited).await;
    assert_eq!(titles(&after), [BULK]);
    assert_eq!(applied(&backend, &after[0], &edited).as_ref(), Some(&kept));

    open_php(&backend, &uri, CONTROLLER).await;
    edit_without_parsing(&backend, &uri, &edited);
    assert_eq!(applied(&backend, &before[0], &edited), Some(kept));
}

/// A parameter that has no name yet is not kept by the parser, and with it
/// goes the only use of its type.
fn broken() -> String {
    CONTROLLER.replace("StoreOrder $order", "StoreOrder ")
}

/// Whether the project shows its diagnostics or not, a file with a syntax
/// error keeps its imports, and one without loses those it does not use.
#[tokio::test]
async fn unused_imports_are_removed_only_without_a_syntax_error() {
    for config in [
        "",
        "[[diagnostics.ignore]]\npath = \"tests/**\"\n",
        "[diagnostics]\nexclude = [\"tests/**\"]\n",
        "[diagnostics]\nenabled = false\n",
    ] {
        let (backend, dir) = create_psr4_workspace("{}", &[(".phpantom.toml", config)]);
        initialize_with_options(&backend, dir.path(), None).await;
        let uri = Uri::from_file_path(dir.path().join("tests/OrderController.php")).unwrap();

        open_php(&backend, &uri, &broken()).await;
        assert!(
            organize(&backend, &uri, &broken()).await.is_empty(),
            "{config}"
        );
        let menu = code_actions_via_server(&backend, &uri, whole(&broken()))
            .await
            .unwrap_or_default();
        assert!(find_action(&menu, BULK).is_none(), "{config}");

        open_php(&backend, &uri, CONTROLLER).await;
        let actions = organize(&backend, &uri, CONTROLLER).await;
        assert_eq!(titles(&actions), [BULK], "{config}");
        assert_eq!(
            applied(&backend, &actions[0], CONTROLLER),
            Some(CONTROLLER.replace("use App\\Requests\\Another;\n", "")),
            "{config}"
        );
    }
}

/// An action offered on a valid file does nothing once the file is broken,
/// and a menu that arrives before the parse of the edit that broke it is
/// offered nothing taken from the text before.
#[tokio::test]
async fn an_edit_that_breaks_the_file_withdraws_the_removal() {
    let backend = create_test_backend();
    let uri = absolute_uri("OrderController.php");
    open_php(&backend, &uri, CONTROLLER).await;
    let actions = organize(&backend, &uri, CONTROLLER).await;
    assert_eq!(titles(&actions), [BULK]);

    edit_without_parsing(&backend, &uri, &broken());
    let menu = code_actions_via_server(&backend, &uri, whole(&broken()))
        .await
        .unwrap_or_default();
    assert!(find_action(&menu, BULK).is_none());
    assert_eq!(applied(&backend, &actions[0], &broken()), None);

    open_php(&backend, &uri, CONTROLLER).await;
    assert!(applied(&backend, &actions[0], CONTROLLER).is_some());
}

/// The `Unused import …` messages for `content`.
fn unused_imports(content: &str) -> Vec<String> {
    let backend = create_test_backend();
    let mut messages: Vec<String> = crate::common::collect_diagnostics_with(
        &backend,
        content,
        Backend::collect_unused_import_diagnostics,
    )
    .into_iter()
    .map(|d| message_text(&d.message).to_string())
    .collect();
    messages.sort();
    messages
}

#[test]
fn function_and_constant_imports_are_checked_for_use() {
    let content = r#"<?php
namespace App;

use function Lib\used_fn;
use function Lib\unused_fn;
use const Lib\USED_CONST;
use const Lib\UNUSED_CONST;

used_fn(USED_CONST);
"#;
    assert_eq!(
        unused_imports(content),
        [
            "Unused import Lib\\UNUSED_CONST",
            "Unused import Lib\\unused_fn",
        ]
    );
}

/// `Foo::class` and `Foo::BAR` written as docblock types name the class.
#[test]
fn an_import_named_by_a_class_constant_docblock_type_is_used() {
    let content = r#"<?php
namespace App;

use Lib\C as E;
use Lib\D;
use Lib\Unused;

/** @param E::class $s */
function foo(string $s): void {}

/** @return D::FIRST|D::SECOND */
function bar(): int { return 1; }
"#;
    assert_eq!(unused_imports(content), ["Unused import Lib\\Unused"]);
}

/// A function import is used by a call, not by a class or constant of the
/// same name, and the other way round.
#[test]
fn an_import_is_used_only_by_its_own_kind() {
    let content = r#"<?php
namespace App;

use Lib\Table;
use function Lib\table;
use const Lib\TABLE;

table();
"#;
    assert_eq!(
        unused_imports(content),
        ["Unused import Lib\\TABLE", "Unused import Lib\\Table"]
    );
}

/// A name written with a leading `\` is resolved without the import table,
/// so it does not use an import of the same name.
#[test]
fn a_fully_qualified_name_does_not_use_an_import() {
    let content = r#"<?php
namespace App;

use DateTimeImmutable;
use ArrayObject;
use Lib\Models;
use Countable;
use function strlen;
use function trim;
use const PHP_EOL;
use const E_ALL;

final class Season implements Countable {
    public function a(): \DateTimeImmutable {
        echo \PHP_EOL, E_ALL;
        trim('');
        new \Models\User();
        return \DateTimeImmutable::createFromMutable(new \DateTime());
    }
    public function b(): int { return \strlen(\ArrayObject::class); }
    public function count(): int { return 0; }
}
"#;
    assert_eq!(
        unused_imports(content),
        [
            "Unused import ArrayObject",
            "Unused import DateTimeImmutable",
            "Unused import Lib\\Models",
            "Unused import PHP_EOL",
            "Unused import strlen",
        ]
    );
}

/// Each `namespace` block's function imports are checked against the calls
/// in that block alone.
#[test]
fn function_imports_are_checked_per_namespace_block() {
    let content = r#"<?php
namespace A {
    use function Lib\helper;
    helper();
}

namespace B {
    use function Lib\helper;
}
"#;
    let backend = create_test_backend();
    let diagnostics = crate::common::collect_diagnostics_with(
        &backend,
        content,
        Backend::collect_unused_import_diagnostics,
    );
    assert_eq!(diagnostics.len(), 1, "got {diagnostics:?}");
    assert_eq!(diagnostics[0].range.start.line, 7);
}

/// A `case` label is a reference like any other expression: a class
/// constant or an imported constant matched there keeps its import.
#[test]
fn an_import_used_only_in_a_switch_case_is_kept() {
    let backend = create_test_backend();
    let content = "<?php\nuse App\\Status;\nuse const E_STRICT;\n\nfunction f(int $s): void {\n    switch ($s) {\n        case Status::Open:\n        case E_STRICT:\n            break;\n    }\n}\n";
    for line in [1, 2] {
        let actions = actions_at(&backend, content, line, 4);
        assert!(
            find_action(&actions, SINGLE).is_none(),
            "the import on line {line} is used by a case label"
        );
    }
}

/// The name written in a string, in docblock prose, or as a property name
/// is not a reference to the imported class.
#[test]
fn a_name_that_only_appears_as_text_does_not_keep_its_import() {
    let backend = create_test_backend();
    let content = "<?php\nuse App\\Address;\n\n/** @param object $o An Address or similar */\nfunction f(object $o): string {\n    return 'Address' . $o->Address;\n}\n";
    let actions = actions_at(&backend, content, 1, 4);
    assert!(find_action(&actions, SINGLE).is_some());
}

/// A tag is only read in a docblock: in a plain `//`, `#` or `/* */` comment
/// it is text, whichever tag it is.
#[test]
fn an_import_named_by_a_tag_in_a_plain_comment_is_unused() {
    let content = r#"<?php
namespace App;

use Http\InDocblock;
use Http\SeenInBlock;
use Http\SeenInHash;
use Http\SeenInLine;
use Http\LinkedInLine;

final class SanctumSession {
    public function handle(): void {
        // @see SeenInLine::impersonate()
        // {@link LinkedInLine::impersonate()}
        # see also {@see SeenInHash}.
        /* @see SeenInBlock */
        /** @see InDocblock::impersonate() */
    }
}
"#;
    assert_eq!(
        unused_imports(content),
        [
            r"Unused import Http\LinkedInLine",
            r"Unused import Http\SeenInBlock",
            r"Unused import Http\SeenInHash",
            r"Unused import Http\SeenInLine",
        ]
    );
}

/// An `@link` tag in a docblock uses the import of the class it names; the
/// address or the label of one does not.
#[test]
fn an_import_named_by_a_link_tag_is_used() {
    let content = r#"<?php
namespace App;

use Http\OrdersController;
use Http\Invoice;
use Http\Addressed;
use Http\Labelled;

/**
 * Runs {@link OrdersController::index()} for {@link Invoice an invoice}.
 *
 * @link https://example.com/Addressed::index() Labelled
 */
final class SanctumSession {}
"#;
    assert_eq!(
        unused_imports(content),
        [
            "Unused import Http\\Addressed",
            "Unused import Http\\Labelled",
        ]
    );
}

/// A plain comment that is one `@var` tag types its variable through the
/// file's imports, as the docblock it stands for does, so the names in it
/// use them.  A plain comment that mentions `@var` in its prose does not.
#[test]
fn an_import_named_by_a_var_tag_in_a_plain_comment_is_used() {
    let content = r#"<?php
namespace App;

use Shop\Product;
use Shop\Item;
use Shop\Quote;
use Shop\Mentioned;

function render(object $product, iterable $items): void {
    /* @var $product Product */
    foreach ($items as $item) {
        /*
         * @var Item|Quote $item
         */
        echo $product->getName(), $item->getSku();
    }
    /* see the @var Mentioned $x on the template */
}
"#;
    assert_eq!(unused_imports(content), ["Unused import Shop\\Mentioned"]);
}

/// `@var $order Order`, the variable first, names its type after the
/// variable, as PhpStorm reads it.
#[test]
fn an_import_named_by_a_var_tag_written_variable_first_is_used() {
    let content = r#"<?php
namespace App;

use Shop\Order;
use Shop\Address;
use Shop\Unused;

function render(object $order): void {
    /** @var $order Order */
    echo $order->getId();
    /** @var $address Address|null the shipping address */
    $address = $order->getShippingAddress();
}
"#;
    assert_eq!(unused_imports(content), ["Unused import Shop\\Unused"]);
}

/// A Doctrine-style annotation names its class through the file's imports,
/// at the start of a docblock line or nested in another one's arguments.
#[test]
fn an_import_named_by_an_annotation_is_used() {
    let content = r#"<?php
namespace App;

use Doctrine\ORM\Mapping as ORM;
use Symfony\Component\Routing\Annotation\Route;
use Drupal\Core\Annotation\Translation;
use Drupal\Core\Block\Annotation\Block;
use Http\Mentioned;
use Http\Group;

/**
 * @ORM\Entity
 * @Block(admin_label = @Translation("Users"))
 * @group slow
 */
final class User
{
    /** @Route("/users", name="Mentioned") */
    public function list(): void {}
}
"#;
    assert_eq!(
        unused_imports(content),
        ["Unused import Http\\Group", "Unused import Http\\Mentioned",]
    );
}

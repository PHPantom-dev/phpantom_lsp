use crate::common::message_text;
use crate::common::{
    create_psr4_workspace, create_psr4_workspace_with_stubs, create_test_backend,
    create_test_backend_with_closure_stub, create_test_backend_with_exception_stubs,
    create_test_backend_with_full_stubs, create_test_backend_with_stubs, open_php_str,
    slow_diagnostic_messages, unknown_member_diagnostics_with_scope_cache,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// A minimal global SPL `Iterator` stub: it deliberately does NOT declare
/// `accept()`, so any diagnostic flagging `accept` proves the instance was
/// wrongly resolved to the global stub instead of the project class.
static ITERATOR_STUB: &str = "<?php\ninterface Iterator { public function next(): void; }\n";

// ─── Helpers for scope-cache-enabled diagnostics ────────────────────────────

// ─── Helpers ────────────────────────────────────────────────────────────────

/// Open a file, trigger `update_ast`, then collect unknown-member diagnostics.
fn unknown_member_diagnostics(
    backend: &phpantom_lsp::Backend,
    uri: &str,
    text: &str,
) -> Vec<Diagnostic> {
    backend.update_ast(uri, text);
    let mut out = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut out);
    out
}

// ═══════════════════════════════════════════════════════════════════════════
// Startup race: resolved-class cache poisoned before indexing completes
// ═══════════════════════════════════════════════════════════════════════════

/// A method inherited from a vendor base class must not be flagged as
/// unknown once indexing has finished, even if the child class was first
/// resolved (by an early hover/completion/diagnostic request) while the
/// vendor parent was not yet in the index.
///
/// Reproduces the reported Symfony controller bug: `redirectToRoute` (an
/// inherited method on `AbstractController`) was flagged `unknown_member`
/// by diagnostics while hover resolved it correctly.  The cause was the
/// resolved-class cache caching a base-only merge of the child (parent
/// unresolvable mid-indexing) and never invalidating it.  The diagnostic
/// path reads that merged cache; hover walks the parent chain live, which
/// is why hover was unaffected.
#[tokio::test]
async fn inherited_member_not_flagged_after_indexing_completes() {
    // The parent lives in `vendor/` and is therefore only discoverable
    // through the vendor scan that runs during `initialized()` — exactly
    // like a framework base class.  It is NOT in the user's PSR-4 map, so
    // it cannot be resolved before indexing.
    let composer_json = r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#;
    let installed_json = r#"{"packages": [{
        "name": "acme/framework",
        "version": "1.0.0",
        "install-path": "../acme/framework",
        "autoload": {"psr-4": {"Acme\\Framework\\": ""}}
    }]}"#;
    let base = "<?php\nnamespace Acme\\Framework;\nclass BaseController {\n    public function redirectToRoute(string $route): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace(
        composer_json,
        &[
            ("vendor/acme/framework/BaseController.php", base),
            ("vendor/composer/installed.json", installed_json),
        ],
    );

    let uri = "file:///child.php";
    let text = "<?php\nnamespace App;\nuse Acme\\Framework\\BaseController;\nclass BlogController extends BaseController {\n    public function index(): void {\n        $this->redirectToRoute('home');\n    }\n}\n";

    // ── Pre-indexing request poisons the cache ──────────────────────
    // Resolving the child here cannot find the vendor parent, so the
    // merged child is cached without its inherited members.  The method
    // is not flagged yet only because the parent does not load.
    backend.update_ast(uri, text);
    let mut pre = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut pre);
    assert!(
        !pre.iter()
            .any(|d| message_text(&d.message).contains("redirectToRoute")),
        "a member of a class whose parent does not load is not flagged, got: {pre:?}"
    );

    // ── Indexing completes ──────────────────────────────────────────
    // `initialized()` scans the vendor package (indexing the parent)
    // and must invalidate the poisoned merged-class cache.
    backend.initialized(InitializedParams {}).await;

    // ── The same diagnostic pass must now resolve the inherited method ──
    // Note: we deliberately do NOT re-run `update_ast` here — re-parsing
    // the file would evict the cached merge on its own and mask the bug.
    let mut post = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut post);
    assert!(
        !post
            .iter()
            .any(|d| message_text(&d.message).contains("redirectToRoute")),
        "inherited method must resolve once the vendor parent is indexed, got: {post:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Basic detection — instance methods
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_instance_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic, got: {:?}",
        diags
    );
}

/// `@var $block Foo`, variable first, types `$block` as `Foo`, the way
/// PhpStorm reads it. Magento writes its template variables this way.
#[test]
fn var_tag_written_variable_first_types_the_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Foo {
    public function bar(): void {}
}
function make(): mixed { return new Foo(); }

/** @var $block \App\Foo */
$block = make();
$block->bar();
$block->nonexistent();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec!["Method App\\Foo::nonexistent() not found"],
        "{messages:?}"
    );
}

/// A plain comment that is one `@var` tag types its variable as the
/// docblock it stands for would, the way PhpStorm reads it: above an
/// assignment, on its own above the code that uses the variable, inside
/// and above a `foreach`.  A comment that mentions the tag in its prose is
/// no annotation.
#[test]
fn var_tag_in_a_plain_comment_types_the_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Foo {
    public function bar(): void {}
}
function make(): mixed { return new Foo(); }
/** @return list<mixed> */
function all(): array { return [new Foo()]; }

/* @var \App\Foo $assigned */
$assigned = make();
$assigned->first();

$standalone = make();
/* @var $standalone Foo */
$standalone->second();

foreach (all() as $item) {
    /*
     * @var $item Foo
     */
    $item->third();
}

/*@var Foo $each */
foreach (all() as $each) {
    $each->fourth();
}

/**@var Foo $unspaced */
$unspaced = make();
$unspaced->fifth();

/* make() is typed mixed, see the @var Foo $prose below */
$prose = make();
$prose->sixth();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec![
            "Method App\\Foo::first() not found",
            "Method App\\Foo::second() not found",
            "Method App\\Foo::third() not found",
            "Method App\\Foo::fourth() not found",
            "Method App\\Foo::fifth() not found",
        ],
        "{messages:?}"
    );
}

/// A `@var` above a loop or an `if` retypes a variable for the reads below
/// it, even when the variable was read above it with another type.
#[test]
fn var_tag_above_a_loop_retypes_a_variable_read_before_it() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
interface Product {
    public function getSku(): string;
}
/** @param object $entity */
function handle($entity, array $links): void {
    $entity->getTypeId();
    /** @var Product $entity */
    foreach ($links as $link) {
        echo $link;
    }
    $entity->setLinks(null);
    /* @var $entity Product */
    if ($links) {
        $entity->setOptions(null);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec![
            "Method App\\Product::setLinks() not found",
            "Method App\\Product::setOptions() not found",
        ],
        "{messages:?}"
    );
}

/// A member read through a dynamic property name is whichever property the
/// name picks, not the object the property is read from.
#[test]
fn member_on_dynamic_property_is_not_checked_against_the_holder() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Money {
    public function equals($other): bool { return true; }
}
class Holder {
    public Money $price;
}
function compare(Holder $holder, string $column): void {
    $holder->{$column}->equals(1);
    $holder->$column->equals(1);
    $holder->price->missing();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec!["Method Money::missing() not found"],
        "only the access on a known property should be checked"
    );
}

/// A plain `/* … */` comment above a method is not its docblock, so the
/// method does not read an earlier method's `@param` through it.
#[test]
fn plain_comment_above_a_method_does_not_borrow_an_earlier_docblock() {
    let backend = create_test_backend();
    let uri = "file:///plain_comment_docblock.php";
    let text = r#"<?php
class Foo {
    public function fooOnly(): void {}
}

class Bar {
    public function barOnly(): void {}
}

class Probe {
    /** @param Foo $x */
    public function first($x): void {
        $x->fooOnly();
    }

    /* A plain comment, not a docblock. */
    public function second($x): void {
        $x->barOnly();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "`second()`'s `$x` is untyped, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// A value sent into a generator has the type its `@return Generator`
/// declares for it, in diagnostics as in hover and completion.
#[test]
fn flags_unknown_method_on_value_sent_into_generator() {
    let backend = create_test_backend();
    let uri = "file:///generator_send.php";
    let text = r#"<?php
class Request {
    public function getMethod(): string { return ''; }
}

class Processor {
    /** @return \Generator<int, string, Request, void> */
    public function process(): \Generator {
        $request = yield 'ready';
        $request->getMethod();
        $request->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.len() == 1 && messages[0].contains("nonexistent"),
        "Expected one unknown method diagnostic for nonexistent, got: {messages:?}"
    );
}

/// A function declared in any branch of a top-level `if`, or in an `if`
/// nested inside one, is checked like a top-level function.
#[test]
fn flags_unknown_method_in_function_declared_in_else_or_nested_if() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
}

if (function_exists('first')) {
} elseif (function_exists('second')) {
    function second(Foo $f): void {
        $f->inElseIf();
    }
} else {
    function first(Foo $f): void {
        $f->inElse();
    }
}

if (PHP_VERSION_ID > 80000) {
    if (!function_exists('third')) {
        function third(Foo $f): void {
            $f->inNestedIf();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    for name in ["inElseIf", "inElse", "inNestedIf"] {
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains(name)),
            "Expected unknown method diagnostic for {name}, got: {:?}",
            diags
        );
    }
}

/// A class declared inside a top-level `if` (the `class_exists` guard) is
/// checked like any other, and its methods do not see the file's
/// top-level variables.
#[test]
fn a_class_declared_in_an_if_is_checked_in_its_own_scope() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
}

$page = new Foo();

if (!class_exists('Walker')) {
    class Walker {
        public function typed(Foo $f): void {
            $f->inGuardedClass();
        }
        public function untyped($page): void {
            $page->notTheTopLevelOne();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().any(|m| m.contains("inGuardedClass")),
        "{messages:?}"
    );
    assert!(
        !messages.iter().any(|m| m.contains("notTheTopLevelOne")),
        "{messages:?}"
    );
}

#[test]
fn no_diagnostic_for_existing_instance_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->bar();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing method, got: {:?}",
        diags
    );
}

/// A `use function` import belongs to the `namespace` block that declares
/// it, so the same bare name in another block still falls back to the
/// global function.
#[test]
fn function_import_stays_in_its_namespace_block() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Lib {
    class Widget { public function spin(): void {} }
    function make(): Widget { return new Widget(); }
}
namespace {
    class Gadget { public function press(): void {} }
    function make(): Gadget { return new Gadget(); }
}
namespace A {
    use function Lib\make;
    $widget = make();
    $widget->spin();
}
namespace B {
    $gadget = make();
    $gadget->spin();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(
        lines,
        vec![16],
        "Only block B's `make()` is the global Gadget one, got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("Gadget"),
        "got: {:?}",
        diags
    );
}

/// PHP shares one global variable scope across a file's `namespace`
/// blocks, so a variable assigned in one block keeps its type in the next.
#[test]
fn top_level_variable_carries_across_namespace_blocks() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace A {
    class Widget { public function spin(): void {} }
    $x = new Widget();
    $x->nope();
}
namespace B {
    $x->spin();
    $x->gone();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(
        lines,
        vec![4, 8],
        "`$x` is still the Widget in block B, got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[1].message).contains("gone"),
        "got: {:?}",
        diags
    );
}

/// The same call written at the top level of several `namespace` blocks
/// names a different function in each, so one block's answer must not
/// stand in for another's.
#[test]
fn same_call_text_in_two_namespace_blocks_resolves_per_block() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Lib {
    class Widget { public function spin(): void {} }
    function make(): Widget { return new Widget(); }
}
namespace {
    class Gadget { public function press(): void {} }
    function make(): Gadget { return new Gadget(); }
}
namespace A {
    use function Lib\make;
    make()->spin();
}
namespace B {
    make()->spin();
}
namespace C {
    use function Lib\make;
    make()->spin();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(
        lines,
        vec![14],
        "Only block B's `make()` is the global Gadget one, got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("Gadget"),
        "got: {:?}",
        diags
    );
}

/// A class name written at the top level of two `namespace` blocks is
/// resolved through each block's own imports.
#[test]
fn same_class_subject_in_two_namespace_blocks_resolves_per_block() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace X {
    class Foo { public static function fromX(): void {} }
}
namespace Y {
    class Foo { public static function fromY(): void {} }
}
namespace A {
    use X\Foo;
    Foo::fromX();
}
namespace B {
    use Y\Foo;
    Foo::fromY();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "each block should resolve `Foo` through its own import, got: {:?}",
        diags
    );
}

/// `self::make()` names a different class in each class of a file, so what
/// it returns in one class must not stand in for another's.
#[test]
fn same_self_call_in_two_classes_resolves_per_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class A {
    public static function make(): static { return new static(); }
    public function onlyA(): void {}
    public function run(): void { self::make()->onlyA(); }
}
class B {
    public static function make(): static { return new static(); }
    public function onlyB(): void {}
    public function run(): void { self::make()->onlyB(); }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "each class's `self::make()` should return that class, got: {:?}",
        diags
    );
}

/// A chain broken in one `namespace` block says nothing about the same text
/// in another, where the call it starts from names a different function.
#[test]
fn a_broken_chain_in_one_namespace_block_does_not_hide_one_in_another() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Lib {
    class Widget { public function spin(): Widget { return $this; } }
    function make(): Widget { return new Widget(); }
}
namespace {
    class Gadget { public function press(): Gadget { return $this; } }
    function make(): Gadget { return new Gadget(); }
}
namespace A {
    make()->spin()->press();
}
namespace B {
    use function Lib\make;
    make()->spin()->press();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let reported: Vec<(u32, &str)> = diags
        .iter()
        .map(|d| (d.range.start.line, message_text(&d.message)))
        .collect();
    assert_eq!(
        reported,
        vec![
            (10, "Method Gadget::spin() not found"),
            (14, "Method Lib\\Widget::press() not found"),
        ],
        "got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Basic detection — instance properties
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_instance_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public string $name = '';
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->missing;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")
                && message_text(&d.message).contains("not found")),
        "Expected unknown property diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_existing_instance_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public string $name = '';
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->name;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing property, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Basic detection — static methods
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_static_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public static function bar(): void {}
}

Foo::nonexistent();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown static method diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_existing_static_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public static function bar(): void {}
}

Foo::bar();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing static method, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Basic detection — constants
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_class_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    const BAR = 1;
}

$x = Foo::MISSING;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("MISSING")
                && message_text(&d.message).contains("not found")),
        "Expected unknown constant diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_existing_class_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    const BAR = 1;
}

$x = Foo::BAR;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing constant, got: {:?}",
        diags
    );
}

/// PHP 8.3 lets a constant declare a type, and `final` may be written on
/// either side of the visibility. Every spelling declares a constant that is
/// there to be read, from inside the class and from outside it.
#[test]
fn no_diagnostic_for_a_typed_class_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class SiteCertificate {
    final public const string ZERO_SSL = 'ZeroSSL';
    public final const string LETS_ENCRYPT = 'LetsEncrypt';
    final const string ACME = 'Acme';
    public const int RETRIES = 3;
    public const array PROVIDERS = ['ZeroSSL'];

    public function issuer(): string
    {
        return self::ZERO_SSL . static::LETS_ENCRYPT . self::ACME;
    }
}

$x = SiteCertificate::ZERO_SSL;
$y = SiteCertificate::RETRIES;
$z = SiteCertificate::PROVIDERS;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for typed class constants, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Static properties
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_existing_static_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Config {
    public static string $appName = 'test';
}

$name = Config::$appName;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing static property, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// ::class magic constant
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_class_keyword() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {}

$name = Foo::class;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for ::class, got: {:?}",
        diags
    );
}

/// `class` is a keyword, so PHP accepts `Foo::CLASS` as the class name too.
#[test]
fn no_diagnostic_for_class_keyword_in_any_case() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
}

$name = Foo::CLASS;
$foo = new $name();
$foo->bar();
$foo->missing();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages.len(),
        1,
        "only the missing method should be flagged, got: {messages:?}"
    );
    assert!(messages[0].contains("missing"), "got: {messages:?}");
}

/// PHP 8.0 accepts any parenthesised expression as the operand of `new`.
#[test]
fn new_on_parenthesised_class_name_expression_resolves() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class User {
    public function bar(): void {}
}

class Factory {
    /** @var class-string<User> */
    public string $class = User::class;
}

function test(Factory $factory): void {
    $a = new (User::class)();
    $a->bar();
    $a->missingA();

    $b = new ('App\\User')();
    $b->bar();
    $b->missingB();

    $c = new ($factory->class)();
    $c->bar();
    $c->missingC();

    (new (User::class)())->missingD();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let mut messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    messages.sort_unstable();
    assert_eq!(messages.len(), 4, "got: {messages:?}");
    for (message, name) in messages
        .iter()
        .zip(["missingA", "missingB", "missingC", "missingD"])
    {
        assert!(message.contains(name), "got: {messages:?}");
    }
}

/// A member access written directly on `new $var` builds the class the
/// variable names, whatever kind of class name it holds.
#[test]
fn member_access_on_new_variable_resolves_the_instance() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class Customer {
    public function name(): string { return ''; }
}

/** @param array<string, class-string<Customer>> $map */
function f(Customer $c, array $map, string $type): void {
    $class = $c::class;
    echo (new $class())->name();
    (new $class())->missingA();
    (new $class)->missingB();
    (new $class('extra'))->missingE();
    new $class()->missingF();

    $runtime = get_class($c);
    echo (new $runtime())->name();
    (new $runtime())->missingG();

    $literal = 'App\\Customer';
    echo (new $literal())->name();
    (new $literal())->missingC();

    $mapped = $map[$type] ?? null;
    if ($mapped === null) {
        return;
    }
    echo (new $mapped())->name();
    (new $mapped())->missingD();
}
"#;
    backend.update_ast(uri, text);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut out);
    let mut messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    messages.sort_unstable();
    let expected = [
        "missingA", "missingB", "missingC", "missingD", "missingE", "missingF", "missingG",
    ];
    assert_eq!(messages.len(), expected.len(), "got: {messages:?}");
    for (message, name) in messages.iter().zip(expected) {
        assert!(message.contains(name), "got: {messages:?}");
    }
}

/// `new $obj` builds another instance of the object's class.
#[test]
fn member_access_on_new_from_an_instance_resolves_its_class() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class Customer {
    public function name(): string { return ''; }
}

function f(Customer $c, ?Customer $maybe): void {
    echo (new $c())->name();
    (new $c())->missingA();
    if ($maybe !== null) {
        (new $maybe())->missingB();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut out = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut out);
    let mut messages: Vec<&str> = out.iter().map(|d| message_text(&d.message)).collect();
    messages.sort_unstable();
    assert_eq!(messages.len(), 2, "got: {messages:?}");
    for (message, name) in messages.iter().zip(["missingA", "missingB"]) {
        assert!(message.contains(name), "got: {messages:?}");
    }
}

// ═══════════════════════════════════════════════════════════════════════════
// Magic method suppression
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_when_class_has_magic_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Magic {
    public function __call(string $name, array $args): mixed {}
}

class Consumer {
    public function run(): void {
        $m = new Magic();
        $m->anything();
        $m->whatever();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Methods dispatched through __call are valid and must not be flagged, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_when_class_has_magic_get() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class DynProps {
    public function __get(string $name): mixed {}
}

class Consumer {
    public function run(): void {
        $d = new DynProps();
        $d->anything;
        $d->whatever;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected when __get exists, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_when_class_has_magic_call_static() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class StaticMagic {
    public static function __callStatic(string $name, array $args): mixed {}
}

StaticMagic::anything();
StaticMagic::whatever();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Static methods dispatched through __callStatic are valid and must not be flagged, got: {:?}",
        diags
    );
}

#[test]
fn magic_call_does_not_suppress_property_diagnostics() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Magic {
    public function __call(string $name, array $args): mixed {}
}

class Consumer {
    public function run(): void {
        $m = new Magic();
        $m->missingProp;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    // __call only handles method calls, not property access.
    // Without __get, property access should still be flagged.
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missingProp")
                && message_text(&d.message).contains("not found")),
        "Expected unknown property diagnostic even with __call (no __get), got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Inherited magic methods
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_when_parent_has_magic_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public function __call(string $name, array $args): mixed {}
}

class Child extends Base {}

class Consumer {
    public function run(): void {
        $c = new Child();
        $c->anything();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Method inherited through a parent's __call is valid and must not be flagged, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_when_trait_has_magic_get() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait DynamicProperties {
    public function __get(string $name): mixed {}
}

class Widget {
    use DynamicProperties;
}

class Consumer {
    public function run(): void {
        $w = new Widget();
        $w->anything;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected when trait provides __get, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Inheritance — methods, properties, constants
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_inherited_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public function baseMethod(): void {}
}

class Child extends Base {}

class Consumer {
    public function run(): void {
        $c = new Child();
        $c->baseMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for inherited method, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_inherited_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public string $baseProp = '';
}

class Child extends Base {}

class Consumer {
    public function run(): void {
        $c = new Child();
        $c->baseProp;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for inherited property, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_inherited_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    const BASE_CONST = 42;
}

class Child extends Base {}

$x = Child::BASE_CONST;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for inherited constant, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Trait members
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_trait_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait Greetable {
    public function greet(): string { return 'hello'; }
}

class Greeter {
    use Greetable;
}

class Consumer {
    public function run(): void {
        $g = new Greeter();
        $g->greet();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for trait method, got: {:?}",
        diags
    );
}

/// An enum's trait `use` keeps its `as` aliases and `@use` generics, the
/// way a class's does.
#[test]
fn enum_trait_use_keeps_aliases_and_generics() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait Greets {
    public function hello(): string { return 'hi'; }
}

/** @template T */
trait Holds {
    /** @return T */
    public function held(): mixed { throw new \Exception(); }
}

class Stamp {
    public function format(): string { return ''; }
}

enum Suit {
    use Greets {
        hello as greet;
    }

    /** @use Holds<Stamp> */
    use Holds;

    case Hearts;
}

class Consumer {
    public function run(): void {
        Suit::Hearts->greet();
        Suit::Hearts->held()->format();
        Suit::Hearts->held()->nope();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec!["Method Stamp::nope() not found"],
        "only the call missing from the `@use` binding should be flagged",
    );
}

#[test]
fn no_diagnostic_for_trait_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait HasName {
    public string $name = '';
}

class User {
    use HasName;
}

class Consumer {
    public function run(): void {
        $u = new User();
        $u->name;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for trait property, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Virtual members (@method / @property / @mixin)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_phpdoc_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @method string getName()
 * @method void setName(string $name)
 */
class VirtualClass {}

class Consumer {
    public function run(): void {
        $v = new VirtualClass();
        $v->getName();
        $v->setName('test');
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @method virtual member, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_phpdoc_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @property string $name
 * @property-read int $id
 */
class VirtualClass {
    public function __get(string $name): mixed {}
}

class Consumer {
    public function run(): void {
        $v = new VirtualClass();
        $v->name;
        $v->id;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @property virtual member, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_mixin_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Helper {
    public function doHelp(): void {}
}

/**
 * @mixin Helper
 */
class Service {}

class Consumer {
    public function run(): void {
        $s = new Service();
        $s->doHelp();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @mixin method, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// $this / self / static / parent contexts
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_method_on_this() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {
        $this->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic for $this->nonexistent(), got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_this_existing_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}

    public function baz(): void {
        $this->bar();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this->bar(), got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_method_on_self() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {
        self::nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic for self::nonexistent(), got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_self_existing_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public static function bar(): void {}

    public function baz(): void {
        self::bar();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for self::bar(), got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_method_on_static() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {
        static::nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic for static::nonexistent(), got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_parent_existing_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public function parentMethod(): void {}
}

class Child extends Base {
    public function childMethod(): void {
        parent::parentMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for parent::parentMethod(), got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Case-insensitive method matching
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn method_matching_is_case_insensitive() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getData(): void {}
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->getdata();
        $f->GETDATA();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "PHP methods are case-insensitive, no diagnostic expected, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Multiple unknown members in one file
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_multiple_unknown_members() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function known(): void {}
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->unknown1();
        $f->known();
        $f->unknown2();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        2,
        "Expected exactly 2 diagnostics, got: {:?}",
        diags
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("unknown1"))
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("unknown2"))
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Unresolvable subject — no false positives
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_when_subject_unresolvable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function getUnknown(): mixed { return null; }

$x = getUnknown();
$x->whatever();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected when subject type is unresolvable, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_when_class_not_found() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
UnknownClass::method();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    // The class itself is unknown — that's a different diagnostic
    // (unknown_classes). We should not also flag the member.
    assert!(
        diags.is_empty(),
        "No member diagnostic expected when the class itself is unknown, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Enum cases
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_enum_case() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Color {
    case Red;
    case Green;
    case Blue;
}

$c = Color::Red;
$d = Color::Green;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for enum case access, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_enum_case() {
    let backend = create_test_backend_with_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Color {
    case Red;
    case Green;
    case Blue;
}

$c = Color::Purple;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("Purple")
                && message_text(&d.message).contains("not found")),
        "Expected unknown member diagnostic for Color::Purple, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_backed_enum_case() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Status: string {
    case Active = 'active';
    case Inactive = 'inactive';
}

$s = Status::Active;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for backed enum case, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Parameter type hint resolution
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_method_via_parameter_type_hint() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Service {
    public function doWork(): void {}
}

class Handler {
    public function handle(Service $svc): void {
        $svc->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic via parameter type, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_method_via_parameter_type_hint() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Service {
    public function doWork(): void {}
}

class Handler {
    public function handle(Service $svc): void {
        $svc->doWork();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing method via parameter, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_method_via_param_docblock_override() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Node {}

class FuncCall extends Node {
    public function isFirstClassCallable(): bool {}
}

class Handler {
    /**
     * @param FuncCall $node
     */
    public function handle(Node $node): void {
        $node->isFirstClassCallable();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing method via @param override, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Interface method access
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_interface_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Renderable {
    public function render(): string;
}

class View implements Renderable {
    public function render(): string { return ''; }
}

class Consumer {
    public function run(Renderable $r): void {
        $r->render();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for interface method, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_method_on_interface() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Renderable {
    public function render(): string;
}

class Consumer {
    public function run(Renderable $r): void {
        $r->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic on interface, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Diagnostic metadata
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn diagnostic_has_warning_severity() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(!diags.is_empty(), "Expected at least one diagnostic");
    assert_eq!(diags[0].severity, Some(DiagnosticSeverity::Warning));
}

#[test]
fn diagnostic_has_code_and_source() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(!diags.is_empty(), "Expected at least one diagnostic");
    assert_eq!(
        diags[0].code,
        Some(Code::String("unknown_member".to_string()))
    );
    assert_eq!(diags[0].source, Some("phpantom".to_string()));
}

#[test]
fn diagnostic_message_includes_class_name() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class MyService {}

class Consumer {
    public function run(): void {
        $s = new MyService();
        $s->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(!diags.is_empty(), "Expected at least one diagnostic");
    assert!(
        message_text(&diags[0].message).contains("MyService"),
        "Diagnostic should mention the class name, got: {}",
        message_text(&diags[0].message)
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Constructor calls should not flag
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_constructor_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function __construct() {}
}

$f = new Foo();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for constructor call, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Method return type chain resolution
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_method_chain_existing_members() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Builder {
    public function where(): Builder { return $this; }
    public function get(): array { return []; }
}

class Service {
    public function query(): Builder { return new Builder(); }
}

class Consumer {
    public function run(): void {
        $s = new Service();
        $s->query()->where();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for valid method chain, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Cross-file resolution (PSR-4)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_member_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Service.php",
            r#"<?php
namespace App;

class Service {
    public function doWork(): void {}
}
"#,
        )],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Service;

class Consumer {
    public function run(Service $svc): void {
        $svc->nonexistent();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic across files, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_existing_member_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Service.php",
            r#"<?php
namespace App;

class Service {
    public function doWork(): void {}
}
"#,
        )],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Service;

class Consumer {
    public function run(Service $svc): void {
        $svc->doWork();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        diags.is_empty(),
        "No diagnostics expected for existing member across files, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Mixed known and unknown in same access chain
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn only_flags_the_unknown_member_not_the_known() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
    public string $name = '';
}

class Consumer {
    public function run(): void {
        $f = new Foo();
        $f->bar();
        $f->name;
        $f->missing;
        $f->alsoMissing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        2,
        "Expected exactly 2 diagnostics (missing, alsoMissing), got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::bar(")),
        "bar() should not be flagged"
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::name(")),
        "name should not be flagged"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Abstract class members
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_abstract_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
abstract class Shape {
    abstract public function area(): float;
}

class Consumer {
    public function run(Shape $s): void {
        $s->area();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for abstract method, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Promoted constructor properties
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_promoted_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class User {
    public function __construct(
        public readonly string $name,
        public readonly string $email,
    ) {}
}

class Consumer {
    public function run(): void {
        $u = new User('John', 'john@example.com');
        $u->name;
        $u->email;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for promoted properties, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Visibility should not affect detection
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_private_method_on_this() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    private function secret(): void {}

    public function bar(): void {
        $this->secret();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    // We don't check visibility — the member exists, so no diagnostic.
    // Visibility violations are a different diagnostic (not implemented yet).
    assert!(
        diags.is_empty(),
        "No diagnostics expected for private method via $this, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_protected_method_on_this() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    protected function helper(): void {}

    public function bar(): void {
        $this->helper();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for protected method via $this, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Empty class produces diagnostic
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_method_on_empty_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Empty_ {}

class Consumer {
    public function run(): void {
        $e = new Empty_();
        $e->anything();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("anything")
                && message_text(&d.message).contains("not found")),
        "Expected unknown method diagnostic on empty class, got: {:?}",
        diags
    );
}

#[test]
fn flags_property_on_empty_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Empty_ {}

class Consumer {
    public function run(): void {
        $e = new Empty_();
        $e->anything;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("anything")
                && message_text(&d.message).contains("not found")),
        "Expected unknown property diagnostic on empty class, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Enum constant access (not a case)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_enum_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Color {
    case Red;
    const DEFAULT = self::Red;
}

$x = Color::DEFAULT;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for enum constant, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Interface virtual members (@method on interface)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_interface_phpdoc_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @method string format()
 */
interface Formattable {}

class Widget implements Formattable {}

class Consumer {
    public function run(): void {
        $w = new Widget();
        $w->format();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for interface @method, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Self constant access
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_self_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    const MAX = 100;

    public function getMax(): int {
        return self::MAX;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for self::MAX, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_self_constant() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    const MAX = 100;

    public function getMin(): int {
        return self::MIN;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("MIN")
                && message_text(&d.message).contains("not found")),
        "Expected unknown constant diagnostic for self::MIN, got: {:?}",
        diags
    );
}

// ── stdClass suppression ────────────────────────────────────────────────

/// stdClass is a universal object container — any property access on it
/// should be silently accepted.
#[test]
fn no_diagnostic_for_property_on_stdclass() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
$obj = new \stdClass();
$obj->anything;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for property access on stdClass, got: {:?}",
        diags
    );
}

/// Method calls on stdClass should also be suppressed.
#[test]
fn no_diagnostic_for_method_on_stdclass() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
$obj = new \stdClass();
$obj->whatever();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for method call on stdClass, got: {:?}",
        diags
    );
}

/// When stdClass appears as a branch in a union type, suppress diagnostics
/// for the entire union since the property could be on the stdClass branch.
#[test]
fn no_diagnostic_for_stdclass_in_union() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Strict {
    public function known(): void {}
}

/** @var Strict|\stdClass $obj */
$obj = new Strict();
$obj->unknown_prop;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected when any union branch is stdClass, got: {:?}",
        diags
    );
}

/// stdClass passed as a parameter type hint should suppress diagnostics.
#[test]
fn no_diagnostic_for_stdclass_parameter() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function process(\stdClass $obj): void {
    $obj->foo;
    $obj->bar;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for property access on stdClass parameter, got: {:?}",
        diags
    );
}

/// A method returning stdClass should suppress diagnostics on the result.
#[test]
fn no_diagnostic_for_stdclass_return_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Factory {
    public function create(): \stdClass {
        return new \stdClass();
    }
}
$f = new Factory();
$f->create()->name;
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for property access on stdClass return type, got: {:?}",
        diags
    );
}

// ── #[\AllowDynamicProperties] ──────────────────────────────────────────

/// A class marked `#[\AllowDynamicProperties]` takes any property, read
/// or written, but its methods are still checked.
#[test]
fn allow_dynamic_properties_accepts_undeclared_properties() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
#[\AllowDynamicProperties]
class Extension {}

function f(Extension $extension): void {
    $extension->sort = 1;
    echo $extension->sort;
    $extension->missing();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "Only the method call is unknown, got: {diags:?}"
    );
    assert!(
        message_text(&diags[0].message).contains("missing"),
        "got: {diags:?}"
    );
}

/// The attribute is inherited: PHP checks it on every ancestor.
#[test]
fn allow_dynamic_properties_is_inherited() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
#[\AllowDynamicProperties]
class Base {}
class Child extends Base {}
class GrandChild extends Child {}

function f(GrandChild $c): void {
    echo $c->sort;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// An unimported bare `AllowDynamicProperties` inside a namespace names
/// `App\AllowDynamicProperties`, not the built-in; an imported one is the
/// built-in.
#[test]
fn allow_dynamic_properties_name_resolves_through_namespace_and_imports() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

#[AllowDynamicProperties]
class NotDynamic {}

function f(NotDynamic $o): void {
    echo $o->sort;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");

    let backend = create_test_backend();
    let text = r#"<?php
namespace App;

use AllowDynamicProperties;

#[AllowDynamicProperties]
class Dynamic {}

function f(Dynamic $o): void {
    echo $o->sort;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

// ═══════════════════════════════════════════════════════════════════════════
// Method return → array access: $c->items()[0]->getLabel()
// ═══════════════════════════════════════════════════════════════════════════

/// When a method returns `Item[]` and the caller indexes inline
/// (`$c->items()[0]->getLabel()`), the element type should resolve
/// and no false "cannot verify" warning should appear.
#[test]
fn no_diagnostic_for_method_return_array_access_bracket_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public function getLabel(): string { return ''; }
}
class Collection {
    /** @return Item[] */
    public function items(): array { return []; }
}
class Consumer {
    public function run(): void {
        $c = new Collection();
        $c->items()[0]->getLabel();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getLabel")),
        "No diagnostic expected for getLabel on Item resolved via method-return array access, got: {:?}",
        diags
    );
}

/// Same pattern with `array<int, Item>` generic return type.
#[test]
fn no_diagnostic_for_method_return_array_access_generic_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public function getLabel(): string { return ''; }
}
class Collection {
    /** @return array<int, Item> */
    public function items(): array { return []; }
}
class Consumer {
    public function run(): void {
        $c = new Collection();
        $c->items()[0]->getLabel();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getLabel")),
        "No diagnostic expected for getLabel on Item resolved via generic method-return array access, got: {:?}",
        diags
    );
}

/// Static method returning an array: `Collection::all()[0]->getLabel()`.
#[test]
fn no_diagnostic_for_function_return_type_resolved_cross_file() {
    // Regression test: standalone functions store return types as short
    // names from the declaring file.  After FQN resolution in update_ast,
    // consumers in other files should resolve the type correctly.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Clock.php",
            r#"<?php
namespace App;

interface Clock {
    public function subMinutes(int $value = 1): Clock;
}
"#,
        )],
    );

    // A helper file that imports Clock via `use` and returns the short name.
    let helpers_uri = "file:///helpers.php";
    let helpers = r#"<?php
use App\Clock;

function now(): Clock {
    // stub
}
"#;
    backend.update_ast(helpers_uri, helpers);

    // Consumer file does NOT import App\Clock — it relies on the
    // function's return type being resolved to FQN at parse time.
    let uri = "file:///test.php";
    let text = r#"<?php
class Consumer {
    public function run(): void {
        now()->subMinutes(5);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("subMinutes")),
        "No diagnostic expected for subMinutes on function return type resolved via FQN, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_self_return_type_in_cross_file_chain() {
    // Regression test: when a cross-file class has a method returning
    // `HasMany<self, $this>` (or any generic with `self`), the `self`
    // keyword must resolve to the *declaring* class, not get looked up
    // via the consuming file's use-map.  Previously, `self` was resolved
    // using `class_info.name` (the short name "TariffCode") which the
    // consuming file's class_loader could not find because it doesn't
    // import TariffCode.  The fix passes the FQN as owning_class_name
    // and uses find_class_by_name in resolve_named_type.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/TariffCode.php",
                r#"<?php
namespace App;

class TariffCode {
    public string $code = '';

    /** @return self[] */
    public function children(): array { return []; }
}
"#,
            ),
            (
                "src/OrderProduct.php",
                r#"<?php
namespace App;

class OrderProduct {
    public function __construct(
        public readonly ?TariffCode $tariffCode = null,
    ) {}
}
"#,
            ),
        ],
    );

    // Consumer file does NOT import App\TariffCode.  The chain
    // $tariffCode->children()[0]->code must still resolve because
    // children() returns `self[]` where `self` = App\TariffCode.
    let uri = "file:///test.php";
    let text = r#"<?php
use App\OrderProduct;

class Consumer {
    public function run(OrderProduct $op): void {
        $tariffCode = $op->tariffCode;
        if ($tariffCode) {
            $first = $tariffCode->children()[0];
            $first->code;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("code")),
        "No diagnostic expected for 'code' on self-referencing return type resolved cross-file, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_static_method_return_array_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public function getLabel(): string { return ''; }
}
class Collection {
    /** @return Item[] */
    public static function all(): array { return []; }
}

function test(): void {
    Collection::all()[0]->getLabel();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getLabel")),
        "No diagnostic expected for getLabel on Item resolved via static method-return array access, got: {:?}",
        diags
    );
}

/// `$app['config']->set(...)` where `Application implements ArrayAccess`
/// without concrete generic annotations should NOT resolve the bracket
/// access to `Application` itself.  With `unresolved-member-access`
/// enabled, it should emit a diagnostic naming what the subject is:
/// `offsetGet()` declares `mixed`, so that is the answer and the
/// diagnostic says so rather than implying the type engine came up short.
#[test]
fn array_access_on_array_access_class_emits_unresolved_diagnostic() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Application implements \ArrayAccess {
    public function offsetExists(mixed $offset): bool { return true; }
    public function offsetGet(mixed $offset): mixed { return null; }
    public function offsetSet(mixed $offset, mixed $value): void {}
    public function offsetUnset(mixed $offset): void {}

    public function useStoragePath(string $path): void {}
}

function test(Application $app): void {
    $app->useStoragePath('/tmp');
    $app['config']->set('logging.default', 'stderr');
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    // $app->useStoragePath() should NOT be flagged (valid method).
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("useStoragePath")),
        "useStoragePath is a valid method on Application, got: {diags:?}",
    );
    // $app['config']->set() should NOT say 'set' is missing on Application.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("Application")),
        "should not report 'set' as missing on Application, got: {diags:?}",
    );
    // $app['config']->set() SHOULD flag that the subject is `mixed`.
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("set")
                && message_text(&d.message).contains("is mixed")),
        "expected unresolved-member-access diagnostic for $app['config']->set(), got: {diags:?}",
    );
}

/// A closure or arrow-function literal used as a member-access subject is a
/// `Closure`, so its members are checked against the `Closure` class even
/// inside a namespace.
#[test]
fn member_access_on_parenthesised_closure_literal_resolves_to_closure() {
    let backend = create_test_backend_with_closure_stub();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class Factory {}

function f(Factory $factory): void {
    $state = (fn(): array => [])->call($factory);
    (function (): int { return 1; })->bindTo($factory);
    (static fn() => 1)->missing();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "closure literal subjects should resolve, got: {diags:?}",
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")
                && message_text(&d.message).contains("Closure")),
        "expected unknown-method diagnostic for 'missing' on Closure, got: {diags:?}",
    );
}

/// An `assertInstanceOf`-style `@phpstan-assert` on an array-index subject
/// (`assertInstanceOf(X::class, $arr['k'])`) must narrow that index so a
/// following member access on it resolves.  Without keying narrowing by the
/// printed subject expression, `$constants['C']->getImage()` was reported as
/// an unresolved member access.
#[test]
fn assert_instanceof_narrows_array_index_subject() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class ASTNode {
    public function getImage(): string { return ''; }
}

class BaseAssert
{
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert =ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, object $actual): void {}
}

class MyTest extends BaseAssert
{
    /**
     * @param array<string, mixed> $constants
     */
    public function testIt(array $constants): void
    {
        static::assertInstanceOf(ASTNode::class, $constants['C']);
        $constants['C']->getImage();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "assertInstanceOf should narrow $constants['C'] to ASTNode, got: {diags:?}",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getImage")),
        "getImage is a valid method on ASTNode, got: {diags:?}",
    );
}

/// A same-named callable invoked in two function bodies resolves through
/// each body's own binding: a bare `Closure` in one does not make `$f()`
/// unresolvable in the other, where `$f` carries the callee's signature.
#[test]
fn bare_closure_in_one_body_does_not_leak_into_another() {
    let backend = create_test_backend_with_closure_stub();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo { public function find(): User { return new User(); } }

function poison(Repo $r): void {
    $f = \Closure::fromCallable([$r, 'find']);
    $f()->name();
}

function clean(Repo $r): void {
    $f = $r->find(...);
    $f()->name();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags.iter().any(|d| d.range.start.line == 11),
        "$f()->name() in clean() should resolve to User, got: {diags:?}",
    );
}

/// The same call on a same-named variable in two bodies resolves through
/// each variable's generic arguments, not the first body's.
#[test]
fn same_call_on_differently_parameterised_variables_resolves_per_body() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Post { public function title(): string { return ''; } }
/** @template T */
final class Box {
    /** @return T */
    public function get(int $i): mixed { return null; }
}

/** @param Box<User> $b */
function a(Box $b): void {
    $b->get(0)->name();
}

/** @param Box<Post> $b */
function b(Box $b): void {
    $b->get(0)->title();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "each $b->get(0) should resolve through its own Box<T>, got: {diags:?}",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Assert narrowing boundary prevents stale diagnostic cache reuse
// ═══════════════════════════════════════════════════════════════════════════

/// When a variable is used in a member access *before* an
/// `assert($var instanceof X)` and then used again *after* the assert,
/// the diagnostic cache must not reuse the pre-assert resolution.
/// Without the assert-offset discriminator in the cache key, the second
/// access would reuse the cached pre-assert type and produce a false
/// positive "property not found" diagnostic.
///
/// This reproduces the real-world Mockery pattern: `mock()` returns
/// `MockInterface`, the test calls `->shouldReceive()` (valid on
/// `MockInterface`), then `assert($x instanceof ConcreteClass)` narrows
/// the type so that `->id` (a property on the concrete class) is valid.
#[test]
fn no_false_positive_after_assert_instanceof() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface MockInterface {
    public function shouldReceive(string $name): self;
}
class MolliePayment {
    public string $id = '';
    public function canBeRefunded(): bool { return true; }
}
class TestCase {
    protected function mock(string $class): MockInterface {}
}
class Test extends TestCase {
    public function test(): void {
        $x = $this->mock(MolliePayment::class);
        $x->shouldReceive('canBeRefunded');
        assert($x instanceof MolliePayment);
        echo $x->id;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("id")),
        "No diagnostic expected for 'id' after assert($x instanceof MolliePayment), got: {:?}",
        diags
    );
}

/// Verify that the pre-assert access is still correctly diagnosed when
/// the member does NOT exist on the pre-assert type.
#[test]
fn still_flags_unknown_member_before_assert_instanceof() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface MockInterface {
    public function shouldReceive(string $name): self;
}
class MolliePayment {
    public string $id = '';
    public function canBeRefunded(): bool { return true; }
}
class TestCase {
    protected function mock(string $class): MockInterface {}
}
class Test extends TestCase {
    public function test(): void {
        $x = $this->mock(MolliePayment::class);
        echo $x->id;
        assert($x instanceof MolliePayment);
        echo $x->id;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    // The first $x->id (before the assert) should be flagged because
    // $x is MockInterface and MockInterface has no 'id' property.
    let id_diags: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("id"))
        .collect();
    assert_eq!(
        id_diags.len(),
        1,
        "Expected exactly one diagnostic for 'id' (the pre-assert access), got: {:?}",
        id_diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Static return type resolution to concrete subclass
// ═══════════════════════════════════════════════════════════════════════════

/// When a parent class declares `public static function first(): ?static`,
/// calling `ChildClass::first()` should resolve `static` to `ChildClass`,
/// not the parent. No false-positive diagnostics should be emitted for
/// members that exist on the child class.
#[test]
fn no_diagnostic_for_static_return_type_on_subclass_static_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Model {
    /** @return ?static */
    public static function first(): ?static { return null; }
    public function save(): bool { return true; }
}
class AdminUser extends Model {
    public function assignRole(string $role): void {}
}
class Seeder {
    public function run(): void {
        $admin = AdminUser::first();
        $admin->assignRole('admin');
        $admin->save();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected when static return type resolves to subclass, got: {:?}",
        diags
    );
}

/// Same scenario but with a bare `static` return (non-nullable).
#[test]
fn no_diagnostic_for_bare_static_return_type_on_subclass() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Builder {
    /** @return static */
    public static function create(): static { return new static(); }
    public function build(): void {}
}
class AppBuilder extends Builder {
    public function setDebug(): void {}
}
class Factory {
    public function make(): void {
        $b = AppBuilder::create();
        $b->setDebug();
        $b->build();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for bare static return on subclass, got: {:?}",
        diags
    );
}

/// Chained static method calls: `Product::query()->where('x')->get()`
/// where `query()` and `where()` both return `static`.
#[test]
fn no_diagnostic_for_static_return_chained_static_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Model {
    /** @return static */
    public static function query(): static { return new static(); }
    /** @return static */
    public function where(string $col): static { return $this; }
    public function get(): array { return []; }
}
class Product extends Model {
    public function applyDiscount(): void {}
}
class Controller {
    public function index(): void {
        $q = Product::query();
        $q->where('active');
        $q->applyDiscount();
        $q->get();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for chained static return calls, got: {:?}",
        diags
    );
}

/// Cross-file variant: parent with `?static` return lives in a separate
/// PSR-4 file. Accessing subclass-specific members after a static method
/// call should not produce false-positive diagnostics.
#[test]
fn no_diagnostic_for_static_return_type_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/Model.php",
                r#"<?php
namespace App;

class Model {
    /** @return ?static */
    public static function first(): ?static { return null; }
    public function save(): bool { return true; }
}
"#,
            ),
            (
                "src/AdminUser.php",
                r#"<?php
namespace App;

class AdminUser extends Model {
    public function assignRole(string $role): void {}
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\AdminUser;

class Seeder {
    public function run(): void {
        $admin = AdminUser::first();
        $admin->assignRole('admin');
        $admin->save();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        diags.is_empty(),
        "No diagnostics expected when static return type resolves to subclass cross-file, got: {:?}",
        diags
    );
}

// ─── Eloquent relationship property diagnostics ────────────────────────

#[cfg(feature = "laravel")]
#[test]
fn no_diagnostic_for_relationship_property_on_model() {
    // When a model has a relationship method (e.g. translations() returning
    // HasMany<Translation>), the LaravelModelProvider synthesizes a virtual
    // property `$translations` typed as Collection<Translation>.  Accessing
    // this property should not produce a diagnostic.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasMany.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel
 */
class Collection {
    /** @return TModel|null */
    public function first(): mixed { return null; }
}
"#,
            ),
            (
                "src/Translation.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class Translation extends Model {
    public string $locale;
}
"#,
            ),
            (
                "src/Category.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Category extends Model {
    /** @return HasMany<Translation, $this> */
    public function translations(): HasMany { return $this->hasMany(Translation::class); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Category;

class Service {
    public function test(Category $cat): void {
        $items = $cat->translations;
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("translations")),
        "Relationship property 'translations' should be resolved via LaravelModelProvider, got: {:?}",
        diags
    );
}

#[cfg(feature = "laravel")]
#[test]
fn no_diagnostic_for_has_one_relationship_property_on_model() {
    // HasOne relationship produces a virtual property typed as the related model.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasOne.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasOne {}
"#,
            ),
            (
                "src/ImageFile.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class ImageFile extends Model {
    public string $path;
}
"#,
            ),
            (
                "src/Notification.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasOne;

class Notification extends Model {
    /** @return HasOne<ImageFile, $this> */
    public function imageFile(): HasOne { return $this->hasOne(ImageFile::class); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Notification;

class Handler {
    public function process(Notification $notif): void {
        $file = $notif->imageFile;
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("imageFile")),
        "HasOne relationship property 'imageFile' should be resolved via LaravelModelProvider, got: {:?}",
        diags
    );
}

#[cfg(feature = "laravel")]
#[test]
fn no_diagnostic_for_this_relationship_property_inside_model() {
    // Accessing $this->translations inside the model itself (e.g. in a
    // method body) should resolve the virtual relationship property.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasMany.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel
 */
class Collection {
    /** @return TModel|null */
    public function first(): mixed { return null; }
}
"#,
            ),
            (
                "src/Translation.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class Translation extends Model {
    public string $locale;
}
"#,
            ),
        ],
    );

    let uri = "file:///src/Category.php";
    let text = r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Category extends Model {
    /** @return HasMany<Translation, $this> */
    public function translations(): HasMany { return $this->hasMany(Translation::class); }

    public function defaultTranslation(): ?Translation {
        return $this->translations->first();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("translations")),
        "Relationship property '$this->translations' should be resolved inside model, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_belongs_to_associate_method() {
    // Calling a relationship method WITH () returns the relationship object
    // (e.g. BelongsTo).  Methods like associate() should be found on it.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/BelongsTo.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class BelongsTo {
    /** @return TDeclaringModel */
    public function associate(mixed $model): static { return $this; }
    public function dissociate(): static { return $this; }
}
"#,
            ),
            (
                "src/ParentModel.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class ParentModel extends Model {
    public string $name;
}
"#,
            ),
            (
                "src/ChildModel.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class ChildModel extends Model {
    /** @return BelongsTo<ParentModel, $this> */
    public function parent(): BelongsTo { return $this->belongsTo(ParentModel::class); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\ChildModel;
use App\ParentModel;

class Service {
    public function link(ChildModel $child, ParentModel $parent): void {
        $child->parent()->associate($parent);
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("associate")),
        "BelongsTo::associate() should be resolved on relationship method return type, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_belongs_to_with_covariant_this() {
    // When the return type uses `covariant $this` syntax
    // (e.g. BelongsTo<Category, covariant $this>), the type parser
    // should still resolve the BelongsTo class and find its methods.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/BelongsTo.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class BelongsTo {
    /** @return TDeclaringModel */
    public function associate(mixed $model): static { return $this; }
    public function dissociate(): static { return $this; }
}
"#,
            ),
            (
                "src/Category.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class Category extends Model {}
"#,
            ),
            (
                "src/Translation.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class Translation extends Model {
    /** @return BelongsTo<Category, covariant $this> */
    public function category(): BelongsTo { return $this->belongsTo(Category::class); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Translation;
use App\Category;

class Service {
    public function link(Translation $trans, Category $cat): void {
        $trans->category()->associate($cat);
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("associate")),
        "BelongsTo::associate() should be resolved even with 'covariant $this' syntax, got: {:?}",
        diags
    );
}

#[cfg(feature = "laravel")]
#[test]
fn no_diagnostic_for_relationship_property_inferred_from_body() {
    // When a relationship method has no @return annotation but the body
    // contains `$this->hasMany(Related::class)`, the parser infers the
    // return type and the LaravelModelProvider should synthesize a virtual
    // property from it.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasMany.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel
 */
class Collection {}
"#,
            ),
            (
                "src/Comment.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class Comment extends Model {
    public string $body;
}
"#,
            ),
            (
                "src/Post.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class Post extends Model {
    public function comments() { return $this->hasMany(Comment::class); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Post;

class Handler {
    public function test(Post $post): void {
        $items = $post->comments;
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("comments")),
        "Body-inferred relationship property 'comments' should be resolved, got: {:?}",
        diags
    );
}

#[cfg(feature = "laravel")]
#[test]
fn no_diagnostic_for_relationship_property_with_mixed_native_return() {
    // In real Laravel projects, relationship methods often declare `mixed`
    // as the native return type with the specific relationship type only
    // in the @return docblock.  The LaravelModelProvider must still
    // synthesize the virtual property from the docblock return type.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasMany.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasOne.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasOne {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/BelongsTo.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class BelongsTo {
    /** @return TDeclaringModel */
    public function associate(mixed $model): static { return $this; }
    public function dissociate(): static { return $this; }
}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel
 */
class Collection {
    /** @return TModel|null */
    public function first(): mixed { return null; }
}
"#,
            ),
            (
                "src/Translation.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class Translation extends Model {
    public string $locale;
}
"#,
            ),
            (
                "src/ImageFile.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class ImageFile extends Model {
    public string $path;
}
"#,
            ),
            (
                "src/Category.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class Category extends Model {
    public string $name;
}
"#,
            ),
            (
                "src/NotificationCategory.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class NotificationCategory extends Model {
    /**
     * @return HasMany<Translation, $this>
     */
    public function translations(): mixed { return $this->hasMany(Translation::class); }

    public function defaultTranslation(): mixed {
        return $this->translations->first();
    }
}
"#,
            ),
            (
                "src/NotificationObject.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasOne;

class NotificationObject extends Model {
    /**
     * @return HasOne<ImageFile, $this>
     */
    public function imageFile(): mixed { return $this->hasOne(ImageFile::class); }

    public function getImagePath(): mixed {
        return $this->imageFile->path;
    }
}
"#,
            ),
            (
                "src/TranslationModel.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class TranslationModel extends Model {
    /**
     * @return BelongsTo<Category, covariant $this>
     */
    public function category(): mixed { return $this->belongsTo(Category::class); }
}
"#,
            ),
        ],
    );

    // Test 1: $this->translations inside model (HasMany virtual property)
    let uri1 = "file:///src/NotificationCategory.php";
    let text1 = std::fs::read_to_string(_dir.path().join("src/NotificationCategory.php")).unwrap();
    backend.update_ast(uri1, &text1);
    let mut diags1 = Vec::new();
    backend.collect_unknown_member_diagnostics(uri1, &text1, &mut diags1);
    assert!(
        !diags1
            .iter()
            .any(|d| message_text(&d.message).contains("translations")),
        "HasMany relationship property '$this->translations' with mixed native return should resolve, got: {:?}",
        diags1
    );

    // Test 2: $this->imageFile inside model (HasOne virtual property)
    let uri2 = "file:///src/NotificationObject.php";
    let text2 = std::fs::read_to_string(_dir.path().join("src/NotificationObject.php")).unwrap();
    backend.update_ast(uri2, &text2);
    let mut diags2 = Vec::new();
    backend.collect_unknown_member_diagnostics(uri2, &text2, &mut diags2);
    assert!(
        !diags2
            .iter()
            .any(|d| message_text(&d.message).contains("imageFile")),
        "HasOne relationship property '$this->imageFile' with mixed native return should resolve, got: {:?}",
        diags2
    );

    // Test 3: $translation->category()->associate() (BelongsTo with covariant $this)
    let uri3 = "file:///consumer.php";
    let text3 = r#"<?php
use App\TranslationModel;
use App\Category;

class NotificationCategoryService {
    public function link(TranslationModel $translation, Category $cat): void {
        $translation->category()->associate($cat);
    }
}
"#;
    backend.update_ast(uri3, text3);
    let mut diags3 = Vec::new();
    backend.collect_unknown_member_diagnostics(uri3, text3, &mut diags3);
    assert!(
        !diags3
            .iter()
            .any(|d| message_text(&d.message).contains("associate")),
        "BelongsTo::associate() should be found when method returns mixed with @return BelongsTo<..., covariant $this>, got: {:?}",
        diags3
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// @mixin with template parameter resolved via property generic type
// ═══════════════════════════════════════════════════════════════════════════

/// When a class declares `@template TWraps` and `@mixin TWraps`, and a
/// property is typed as `Wrapper<ConcreteApi>`, calling methods from
/// `ConcreteApi` on the property should NOT produce unknown_member
/// diagnostics.  This is the Klaviyo SDK pattern.
#[test]
fn no_diagnostic_for_mixin_template_param_via_property_generic() {
    let backend = create_test_backend();

    let wrapper_uri = "file:///Subclient.php";
    let wrapper_text = r#"<?php
/**
 * @template TWraps of object
 * @mixin TWraps
 */
class Subclient {
    public function getApiInstance(): object {}
}
"#;

    let api_uri = "file:///EventsApi.php";
    let api_text = r#"<?php
class EventsApi {
    public function createEvent(array $body): array {}
    public function getEvents(string $filter): array {}
}
"#;

    let consumer_uri = "file:///KlaviyoClient.php";
    let consumer_text = r#"<?php
class KlaviyoClient {
    /** @var Subclient<EventsApi> */
    public $Events;

    function test() {
        $this->Events->createEvent([]);
        $this->Events->getEvents('filter');
        $this->Events->getApiInstance();
    }
}
"#;

    backend.update_ast(wrapper_uri, wrapper_text);
    backend.update_ast(api_uri, api_text);
    backend.update_ast(consumer_uri, consumer_text);

    let diags = unknown_member_diagnostics(&backend, consumer_uri, consumer_text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("createEvent")),
        "createEvent from mixin TWraps→EventsApi should not be flagged, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getEvents")),
        "getEvents from mixin TWraps→EventsApi should not be flagged, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getApiInstance")),
        "Own method getApiInstance should not be flagged, got: {:?}",
        diags
    );
}

/// Calling a method that does NOT exist on the concrete mixin target
/// should still be flagged as unknown_member.
#[test]
fn diagnostic_for_nonexistent_method_on_mixin_template_param() {
    let backend = create_test_backend();

    let wrapper_uri = "file:///Wrapper.php";
    let wrapper_text = r#"<?php
/**
 * @template T of object
 * @mixin T
 */
class Wrapper {}
"#;

    let api_uri = "file:///Api.php";
    let api_text = r#"<?php
class Api {
    public function realMethod(): void {}
}
"#;

    let consumer_uri = "file:///Consumer.php";
    let consumer_text = r#"<?php
class Consumer {
    /** @var Wrapper<Api> */
    public $api;

    function test() {
        $this->api->fakeMethod();
    }
}
"#;

    backend.update_ast(wrapper_uri, wrapper_text);
    backend.update_ast(api_uri, api_text);
    backend.update_ast(consumer_uri, consumer_text);

    let diags = unknown_member_diagnostics(&backend, consumer_uri, consumer_text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("fakeMethod")),
        "fakeMethod does not exist on Api and should be flagged, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// @mixin with template parameter — namespaced (Klaviyo SDK pattern)
// ═══════════════════════════════════════════════════════════════════════════

/// Reproduces the exact Klaviyo SDK pattern with namespaces:
///   - `KlaviyoAPI\Subclient` has `@template TWraps of object` + `@mixin TWraps`
///   - `KlaviyoAPI\KlaviyoAPI` has `/** @var Subclient<EventsApi> */ public $Events;`
///   - A consumer calls `$this->getClient()->Events->createEvent([])`
///
/// The mixin template parameter must resolve through the `@var` generic
/// annotation even when all classes live in different namespaces.
#[test]
fn no_diagnostic_for_mixin_template_param_namespaced_klaviyo_pattern() {
    let backend = create_test_backend();

    let subclient_uri = "file:///vendor/klaviyo/Subclient.php";
    let subclient_text = r#"<?php
namespace KlaviyoAPI;

/**
 * @template TWraps of object
 * @mixin TWraps
 */
class Subclient {
    public function __call(string $name, array $args): mixed {}
}
"#;

    let events_api_uri = "file:///vendor/klaviyo/EventsApi.php";
    let events_api_text = r#"<?php
namespace KlaviyoAPI\API;

class EventsApi {
    public function createEvent(array $body): array {}
    public function getEvents(string $filter): array {}
}
"#;

    let profiles_api_uri = "file:///vendor/klaviyo/ProfilesApi.php";
    let profiles_api_text = r#"<?php
namespace KlaviyoAPI\API;

class ProfilesApi {
    public function getProfiles(?string $additional = null, ?array $fields = null, ?string $filter = null): array {}
    public function updateProfile(string $id, array $body): array {}
}
"#;

    let klaviyo_api_uri = "file:///vendor/klaviyo/KlaviyoAPI.php";
    let klaviyo_api_text = r#"<?php
namespace KlaviyoAPI;

use KlaviyoAPI\API\EventsApi;
use KlaviyoAPI\API\ProfilesApi;

class KlaviyoAPI {
    /** @var Subclient<EventsApi> */
    public $Events;
    /** @var Subclient<ProfilesApi> */
    public $Profiles;
}
"#;

    let service_uri = "file:///src/KlaviyoService.php";
    let service_text = r#"<?php
namespace App\Services;

use KlaviyoAPI\KlaviyoAPI;

class KlaviyoService {
    private ?KlaviyoAPI $client = null;

    private function getClient(): KlaviyoAPI
    {
        return $this->client;
    }

    public function testEvents(): void
    {
        $this->getClient()->Events->createEvent([]);
        $this->getClient()->Events->getEvents('filter');
    }

    public function testProfiles(): void
    {
        $this->getClient()->Profiles->getProfiles(null, ['email'], 'filter');
        $this->getClient()->Profiles->updateProfile('id123', []);
    }
}
"#;

    backend.update_ast(subclient_uri, subclient_text);
    backend.update_ast(events_api_uri, events_api_text);
    backend.update_ast(profiles_api_uri, profiles_api_text);
    backend.update_ast(klaviyo_api_uri, klaviyo_api_text);
    backend.update_ast(service_uri, service_text);

    let diags = unknown_member_diagnostics(&backend, service_uri, service_text);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("createEvent")),
        "createEvent from mixin TWraps→EventsApi should not be flagged, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getEvents")),
        "getEvents from mixin TWraps→EventsApi should not be flagged, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getProfiles")),
        "getProfiles from mixin TWraps→ProfilesApi should not be flagged, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("updateProfile")),
        "updateProfile from mixin TWraps→ProfilesApi should not be flagged, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Scope methods not found on Builder in analyzer chains
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_scope_method_on_builder_in_static_chain() {
    // When a model has scope methods (e.g. scopeWhereIsLuxury), they should be
    // available on the Builder returned by static query methods like
    // whereHas().  The Builder-forwarded methods on the model substitute
    // `static` → `Builder<Model>`, and type_hint_to_classes_typed should
    // inject the model's scope methods onto that Builder.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Builder.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel of \Illuminate\Database\Eloquent\Model
 */
class Builder {
    /** @return static */
    public function where(string $column, mixed $operator = null, mixed $value = null): static { return $this; }
    /** @return static */
    public function whereHas(string $relation, ?\Closure $callback = null): static { return $this; }
    /** @return static */
    public function orderBy(string $column, string $direction = 'asc'): static { return $this; }
    /** @return \Illuminate\Database\Eloquent\Collection<int, TModel> */
    public function get(): Collection { return new Collection(); }
    /**
     * @template TValue
     * @param string $column
     * @return \Illuminate\Support\Collection<int, TValue>
     */
    public function pluck(string $column): \Illuminate\Support\Collection { return new \Illuminate\Support\Collection(); }
}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TKey of array-key
 * @template TModel
 */
class Collection {
    /** @return TModel|null */
    public function first(): mixed { return null; }
}
"#,
            ),
            (
                "illuminate/Support/Collection.php",
                r#"<?php
namespace Illuminate\Support;

/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection {
    /** @return array<TKey, TValue> */
    public function all(): array { return []; }
}
"#,
            ),
            (
                "src/Product.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Builder;

class Product extends Model {
    public function scopeWhereIsLuxury(Builder $query): Builder { return $query->where('is_luxury', true); }
    public function scopeWhereIsDerma(Builder $query): Builder { return $query->where('is_derma', true); }
    public function scopeWhereIsProHairCare(Builder $query): Builder { return $query->where('is_pro_hair_care', true); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Product;

class ProductRepository {
    public function getFiltered(bool $onlyLuxury): void {
        $products = Product::whereHas('translations')
            ->whereIsLuxury()
            ->whereIsDerma()
            ->whereIsProHairCare()
            ->get();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsLuxury")),
        "Scope method 'whereIsLuxury' should be found on Builder<Product>, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsDerma")),
        "Scope method 'whereIsDerma' should be found on Builder<Product>, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsProHairCare")),
        "Scope method 'whereIsProHairCare' should be found on Builder<Product>, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_scope_method_after_wherehas_with_closure() {
    // Same as above but with a closure argument to whereHas, matching
    // the real-world pattern from EventRepository.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Builder.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel of \Illuminate\Database\Eloquent\Model
 */
class Builder {
    /** @return static */
    public function where(string $column, mixed $operator = null, mixed $value = null): static { return $this; }
    /**
     * @param  string  $relation
     * @param  (\Closure(\Illuminate\Database\Eloquent\Builder<TModel>): mixed)|null  $callback
     * @return static
     */
    public function whereHas(string $relation, ?\Closure $callback = null): static { return $this; }
    /**
     * @template TValue
     * @param string $column
     * @return \Illuminate\Support\Collection<int, TValue>
     */
    public function pluck(string $column): \Illuminate\Support\Collection { return new \Illuminate\Support\Collection(); }
}
"#,
            ),
            (
                "illuminate/Support/Collection.php",
                r#"<?php
namespace Illuminate\Support;

/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection {
    /** @return array<TKey, TValue> */
    public function all(): array { return []; }
}
"#,
            ),
            (
                "src/Product.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Builder;

class Product extends Model {
    public function scopeWhereIsBlackFriday(Builder $query): Builder { return $query->where('is_black_friday', true); }
    public function scopeWhereIsVisible(Builder $query): Builder { return $query->where('is_visible', true); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Product;
use Illuminate\Database\Eloquent\Builder;

class EventRepository {
    public function getProductIds(): array {
        $ids = Product::whereHas(
            'translations',
            fn(Builder $query): Builder => $query->where('lang_code', 'en')
        )
            ->whereIsBlackFriday()
            ->whereIsVisible()
            ->pluck('id')
            ->all();
        return $ids;
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsBlackFriday")),
        "Scope method 'whereIsBlackFriday' should be found on Builder<Product>, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsVisible")),
        "Scope method 'whereIsVisible' should be found on Builder<Product>, got: {:?}",
        diags
    );
    // pluck and all should also resolve without issues
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("pluck")),
        "pluck should be found on Builder after scope methods, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_scope_in_when_closure_with_callable_inference() {
    // When a closure parameter is typed as bare `Builder` but the
    // enclosing method's callable signature provides `$this`/`static`,
    // the inferred type is refined to `Builder<Product>` (a supertype
    // match with generic args).  Scope methods are then found on the
    // refined type and should NOT be flagged.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Builder.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel of \Illuminate\Database\Eloquent\Model
 */
class Builder {
    /** @return static */
    public function where(string $column, mixed $operator = null, mixed $value = null): static { return $this; }
    /** @return static */
    public function whereHas(string $relation, ?\Closure $callback = null): static { return $this; }
    /**
     * @param bool $value
     * @param callable(static): static $callback
     * @return static
     */
    public function when(bool $value, callable $callback): static { return $this; }
    /** @return \Illuminate\Database\Eloquent\Collection<int, TModel> */
    public function get(): Collection { return new Collection(); }

    /** @return mixed */
    public function __call(string $method, array $parameters): mixed { return null; }
}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TKey of array-key
 * @template TModel
 */
class Collection {}
"#,
            ),
            (
                "src/Product.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Builder;

class Product extends Model {
    public function scopeWhereIsLuxury(Builder $query): Builder { return $query->where('is_luxury', true); }
    public function scopeWhereIsDerma(Builder $query): Builder { return $query->where('is_derma', true); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Product;
use Illuminate\Database\Eloquent\Builder;

class ProductRepository {
    public function getFiltered(bool $onlyLuxury, bool $onlyDerma): void {
        Product::whereHas('translations')
            ->when($onlyLuxury, fn(Builder $q): Builder => $q->whereIsLuxury())
            ->when($onlyDerma, fn(Builder $q): Builder => $q->whereIsDerma())
            ->get();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    // The callable signature `callable(static)` on `when()` provides
    // `static` as the closure param type.  Since the receiver is
    // `Builder<Product>`, `static` resolves to `Builder<Product>`.
    // The explicit `Builder` type hint is a supertype, so the inferred
    // `Builder<Product>` is preferred — scope methods are found.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsLuxury")),
        "Scope method should be found via callable param inference from when(), got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsDerma")),
        "Scope method should be found via callable param inference from when(), got: {:?}",
        diags
    );

    // Known methods after the scope calls should also resolve.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("get")),
        "Known method 'get' should resolve after scope calls, got: {:?}",
        diags
    );
    // No broken-chain / unresolved diagnostics downstream.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "Chain should not break, got: {:?}",
        diags
    );
}

#[test]
fn scope_on_standalone_bare_builder_param_not_flagged_chain_continues() {
    // When a function parameter is typed as bare `Builder` (no callable
    // inference context), scope methods cannot be verified statically.
    // Because `Builder` defines `__call`, the call is dispatched through
    // it at runtime and must not be flagged (matching PHPStan). The chain
    // continues because Builder's __call return type is patched to
    // `static` during resolution.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Builder.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TModel of \Illuminate\Database\Eloquent\Model
 */
class Builder {
    /** @return static */
    public function where(string $column, mixed $operator = null, mixed $value = null): static { return $this; }
    /** @return static */
    public function orderBy(string $column, string $direction = 'asc'): static { return $this; }
    /** @return \Illuminate\Database\Eloquent\Collection<int, TModel> */
    public function get(): Collection { return new Collection(); }

    /** @return mixed */
    public function __call(string $method, array $parameters): mixed { return null; }
}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TKey of array-key
 * @template TModel
 */
class Collection {}
"#,
            ),
            (
                "src/Product.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Builder;

class Product extends Model {
    public function scopeWhereIsLuxury(Builder $query): Builder { return $query->where('is_luxury', true); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    // Standalone function parameter — no callable inference context.
    let text = r#"<?php
use Illuminate\Database\Eloquent\Builder;

function filterProducts(Builder $query): void {
    $query->whereIsLuxury()->orderBy('name')->get();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(uri, text, &mut diags);

    // Scope method is NOT flagged — Builder defines __call, so the call
    // is valid and dynamically dispatched even without knowing the model.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("whereIsLuxury")),
        "Scope method dispatched through Builder's __call must not be flagged, got: {:?}",
        diags
    );

    // Chain continues — known methods after the scope call
    // should NOT be flagged because __call returns static.
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("orderBy")),
        "Known method 'orderBy' should resolve after __call fallback, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("get")),
        "Known method 'get' should resolve after __call fallback, got: {:?}",
        diags
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "Chain should not break after __call fallback, got: {:?}",
        diags
    );
}

/// Cross-file variant: `Collection::reduce()` loaded via PSR-4 with
/// two method-level `@template` params and a `callable(TReduceInitial|TReduceReturnType, TValue, TKey): TReduceReturnType`
/// parameter.  The return type `TReduceReturnType` must be inferred from the
/// closure's return type annotation even when the Collection class lives in
/// a separate file.
#[test]
fn no_false_positive_on_reduce_two_tpl_cross_file() {
    let composer = r#"{"autoload":{"psr-4":{"App\\":"src/","Illuminate\\Support\\":"vendor/illuminate/support/src/"}}}"#;

    let collection_php = r#"<?php
namespace Illuminate\Support;

/**
 * @template TKey
 * @template TValue
 */
class Collection {
    /**
     * @template TReduceInitial
     * @template TReduceReturnType
     * @param callable(TReduceInitial|TReduceReturnType, TValue, TKey): TReduceReturnType $callback
     * @param TReduceInitial $initial
     * @return TReduceInitial|TReduceReturnType
     */
    public function reduce(callable $callback, mixed $initial = null): mixed {}
}
"#;

    let decimal_php = r#"<?php
namespace App;

class Decimal {
    public function add(Decimal $other): Decimal { return $this; }
    public function getValue(): string { return '0'; }
}
"#;

    let order_product_php = r#"<?php
namespace App;

class OrderProduct {
    public float $price;
}
"#;

    let service_php = r#"<?php
namespace App;

use Illuminate\Support\Collection;

class FlowService {
    public function test(): void {
        /** @var Collection<int, OrderProduct> $products */
        $products = new Collection();
        $products->reduce(fn(Decimal $c, OrderProduct $p): Decimal => $c->add($p->price), new Decimal('0'))->add(new Decimal('1'));
        $products->reduce(fn(Decimal $c, OrderProduct $p): Decimal => $c->add($p->price), new Decimal('0'))->getValue();
    }
}
"#;

    let (backend, _dir) = create_psr4_workspace(
        composer,
        &[
            (
                "vendor/illuminate/support/src/Collection.php",
                collection_php,
            ),
            ("src/Decimal.php", decimal_php),
            ("src/OrderProduct.php", order_product_php),
            ("src/FlowService.php", service_php),
        ],
    );

    let uri = &crate::common::file_uri(&_dir.path().join("src/FlowService.php"));
    let diags = unknown_member_diagnostics(&backend, uri, service_php);

    let chained_diags: Vec<_> = diags
        .iter()
        .filter(|d| !message_text(&d.message).contains("$c"))
        .collect();
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("add")),
        "reduce() should resolve TReduceReturnType=Decimal cross-file, chained 'add' should be known, got: {:?}",
        chained_diags
    );
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("getValue")),
        "reduce() should resolve TReduceReturnType=Decimal cross-file, chained 'getValue' should be known, got: {:?}",
        chained_diags
    );
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "reduce() return type should be fully resolved cross-file when chained, got: {:?}",
        chained_diags
    );
}

/// Cross-file test modelling the real Laravel structure: `Collection` uses
/// a trait `EnumeratesValues` (which defines `reduce()` with
/// `@return TReduceReturnType`) and implements an interface `Enumerable`
/// (which declares `reduce()` with `@return TReduceInitial|TReduceReturnType`).
/// The inheritance merger might pick up the interface's union return type,
/// so the template substitution must handle both template params in the
/// return type union.
///
/// Regression test for template inference through trait + interface + collection reduce.
#[test]
fn no_false_positive_on_reduce_trait_interface_pattern() {
    let composer = r#"{"autoload":{"psr-4":{"App\\":"src/","Illuminate\\Support\\":"vendor/illuminate/support/src/"}}}"#;

    let enumerable_php = r#"<?php
namespace Illuminate\Support;

/**
 * @template TKey
 * @template TValue
 */
interface Enumerable {
    /**
     * @template TReduceInitial
     * @template TReduceReturnType
     * @param callable(TReduceInitial|TReduceReturnType, TValue, TKey): TReduceReturnType $callback
     * @param TReduceInitial $initial
     * @return TReduceInitial|TReduceReturnType
     */
    public function reduce(callable $callback, $initial = null);
}
"#;

    let trait_php = r#"<?php
namespace Illuminate\Support;

trait EnumeratesValues {
    /**
     * @template TReduceInitial
     * @template TReduceReturnType
     * @param callable(TReduceInitial|TReduceReturnType, TValue, TKey): TReduceReturnType $callback
     * @param TReduceInitial $initial
     * @return TReduceReturnType
     */
    public function reduce(callable $callback, $initial = null)
    {
        $result = $initial;
        foreach ($this as $key => $value) {
            $result = $callback($result, $value, $key);
        }
        return $result;
    }
}
"#;

    let collection_php = r#"<?php
namespace Illuminate\Support;

/**
 * @template TKey
 * @template TValue
 * @implements Enumerable<TKey, TValue>
 */
class Collection implements Enumerable {
    use EnumeratesValues;
}
"#;

    let decimal_php = r#"<?php
namespace App;

class Decimal {
    public function add(Decimal $other): Decimal { return $this; }
    public function getValue(): string { return '0'; }
}
"#;

    let order_product_php = r#"<?php
namespace App;

class OrderProduct {
    public float $price;
}
"#;

    let service_php = r#"<?php
namespace App;

use Illuminate\Support\Collection;

class FlowService {
    public function test(): void {
        /** @var Collection<int, OrderProduct> $products */
        $products = new Collection();
        $products->reduce(fn(Decimal $c, OrderProduct $p): Decimal => $c->add($p->price), new Decimal('0'))->add(new Decimal('1'));
        $products->reduce(fn(Decimal $c, OrderProduct $p): Decimal => $c->add($p->price), new Decimal('0'))->getValue();
    }
}
"#;

    let (backend, _dir) = create_psr4_workspace(
        composer,
        &[
            (
                "vendor/illuminate/support/src/Enumerable.php",
                enumerable_php,
            ),
            (
                "vendor/illuminate/support/src/EnumeratesValues.php",
                trait_php,
            ),
            (
                "vendor/illuminate/support/src/Collection.php",
                collection_php,
            ),
            ("src/Decimal.php", decimal_php),
            ("src/OrderProduct.php", order_product_php),
            ("src/FlowService.php", service_php),
        ],
    );

    let uri = &crate::common::file_uri(&_dir.path().join("src/FlowService.php"));
    let diags = unknown_member_diagnostics(&backend, uri, service_php);

    let chained_diags: Vec<_> = diags
        .iter()
        .filter(|d| !message_text(&d.message).contains("$c"))
        .collect();
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("add")),
        "reduce() via trait+interface should resolve TReduceReturnType=Decimal, chained 'add' should be known, got: {:?}",
        chained_diags
    );
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("getValue")),
        "reduce() via trait+interface should resolve TReduceReturnType=Decimal, chained 'getValue' should be known, got: {:?}",
        chained_diags
    );
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "reduce() return type via trait+interface should be fully resolved when chained, got: {:?}",
        chained_diags
    );
}

/// `Collection::reduce()` with two method-level `@template` params
/// (`TReduceInitial`, `TReduceReturnType`) and a callable whose first
/// parameter is the union `TReduceInitial|TReduceReturnType`.  The
/// return type is `TReduceReturnType` which should be inferred from
/// the closure's return type annotation.  Chaining `.add()` on the
/// result must not produce a diagnostic.
///
/// Regression test for reduce with two template parameters.
#[test]
fn no_false_positive_on_reduce_with_two_template_params() {
    let backend = create_test_backend();
    let uri = "file:///test_reduce_two_tpl.php";
    let text = r#"<?php
class Decimal {
    public function add(Decimal $other): Decimal { return $this; }
    public function getValue(): string { return '0'; }
}

class OrderProduct {
    public float $price;
}

/**
 * @template TKey
 * @template TValue
 */
class Collection {
    /**
     * @template TReduceInitial
     * @template TReduceReturnType
     * @param callable(TReduceInitial|TReduceReturnType, TValue, TKey): TReduceReturnType $callback
     * @param TReduceInitial $initial
     * @return TReduceReturnType
     */
    public function reduce(callable $callback, mixed $initial = null): mixed {}
}

class FlowService {
    public function test(): void {
        /** @var Collection<int, OrderProduct> $products */
        $products = new Collection();
        $products->reduce(fn(Decimal $c, OrderProduct $p): Decimal => $c->add($p->price), new Decimal('0'))->add(new Decimal('1'));
        $products->reduce(fn(Decimal $c, OrderProduct $p): Decimal => $c->add($p->price), new Decimal('0'))->getValue();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    // Filter out diagnostics for the inner `$c->add($p->price)` inside
    // the closure — we only care about the chained call after reduce().
    let chained_diags: Vec<_> = diags
        .iter()
        .filter(|d| !message_text(&d.message).contains("$c"))
        .collect();
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("add")),
        "reduce() should resolve TReduceReturnType=Decimal, chained 'add' should be known, got: {:?}",
        chained_diags
    );
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("getValue")),
        "reduce() should resolve TReduceReturnType=Decimal, chained 'getValue' should be known, got: {:?}",
        chained_diags
    );
    assert!(
        !chained_diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "reduce() return type should be fully resolved when chained, got: {:?}",
        chained_diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Forward walker scope cache — assert instanceof narrowing
// ═══════════════════════════════════════════════════════════════════════════

/// `assert($param instanceof self)` inside a method should narrow the
/// parameter from the base class to the enclosing class.  When the
/// diagnostic scope cache is active, the forward walker must apply this
/// narrowing so that members of the subclass are found.
#[test]
fn scope_cache_assert_instanceof_self_narrows_parameter() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class BaseCatalogFeature {
    public function baseMethod(): void {}
}
class SpecificFeature extends BaseCatalogFeature {
    public function specificMethod(): void {}
    public function isBetterThanOther(BaseCatalogFeature $feature): bool {
        assert($feature instanceof self);
        return $feature->specificMethod() !== null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("specificMethod")),
        "No diagnostic expected for 'specificMethod' after assert($feature instanceof self), got: {:?}",
        diags
    );
}

/// Same pattern but with a named class instead of `self`.
#[test]
fn scope_cache_assert_instanceof_named_class_narrows_parameter() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Animal {
    public function breathe(): void {}
}
class Dog extends Animal {
    public function bark(): void {}
}
class Handler {
    public function handle(Animal $pet): void {
        assert($pet instanceof Dog);
        $pet->bark();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("bark")),
        "No diagnostic expected for 'bark' after assert($pet instanceof Dog), got: {:?}",
        diags
    );
}

/// Assert narrowing should apply to body-assigned variables too, not
/// just parameters.
#[test]
fn scope_cache_assert_instanceof_narrows_assigned_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Renderable {
    public function render(): string;
}
class HtmlWidget implements Renderable {
    public function render(): string { return ''; }
    public function toHtml(): string { return ''; }
}
class Consumer {
    public function run(Renderable $r): void {
        $widget = $r;
        assert($widget instanceof HtmlWidget);
        $widget->toHtml();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("toHtml")),
        "No diagnostic expected for 'toHtml' after assert instanceof, got: {:?}",
        diags
    );
}

/// A generic `@phpstan-assert` on a static method declared on a base
/// class must narrow when called through a subclass via `$this->`,
/// `static::`, and `self::` (the PHPUnit `assertInstanceOf` shape).
/// Previously the metadata was only found when the call named the
/// declaring class directly, producing false `unresolved-member-access`
/// positives across PHPUnit-based test suites.
#[test]
fn scope_cache_phpstan_assert_inherited_narrows_via_this_static_self() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Node {
    public function getName(): string { return ''; }
}
class BaseAssert {
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, object $actual): void {}
}
class NodeTest extends BaseAssert {
    public function testThis(mixed $v): void {
        $this->assertInstanceOf(Node::class, $v);
        $v->getName();
    }
    public function testStatic(mixed $v): void {
        static::assertInstanceOf(Node::class, $v);
        $v->getName();
    }
    public function testSelf(mixed $v): void {
        self::assertInstanceOf(Node::class, $v);
        $v->getName();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getName")),
        "No diagnostic expected for 'getName' after inherited assertInstanceOf via \
         $this->/static::/self::, got: {diags:?}",
    );
}

/// A variable assigned by list-destructuring from an unresolvable RHS
/// (e.g. a bare `array` parameter) must still be narrowable by a later
/// `assertInstanceOf`.  Previously the destructured variables were never
/// recorded in scope when the RHS type could not be resolved, so the
/// assert narrowing loop skipped them and `$type->getImage()` produced a
/// bogus `type of '$type' could not be resolved` diagnostic.
#[test]
fn assert_narrows_variable_destructured_from_unresolvable_rhs() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Wanted {
    public function getImage(): string { return ''; }
}
class BaseAssert {
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, object $actual): void {}
}
class ParserTest extends BaseAssert {
    public function testDestructure(array $declarations): void {
        [$type, $variable] = $declarations[0];
        static::assertInstanceOf(Wanted::class, $type);
        $type->getImage();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags.iter().any(
            |d| message_text(&d.message).contains("could not be resolved")
                && message_text(&d.message).contains("getImage")
        ),
        "assertInstanceOf must narrow a list-destructured variable from an \
         unresolvable RHS, got: {diags:?}",
    );
}

/// A variable holding a `::class` literal (e.g. `$cls = Wanted::class;`)
/// used as the class-string argument to `assertInstanceOf` must narrow
/// the subject the same way the inlined `Wanted::class` literal does.
#[test]
fn assert_narrows_via_variable_class_string_argument() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Wanted {
    public function getImage(): string { return ''; }
}
class BaseAssert {
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, object $actual): void {}
}
class ParserTest extends BaseAssert {
    public function testDestructure(array $declarations): void {
        $expectedTypeClass = Wanted::class;
        [$type, $variable] = $declarations[0];
        static::assertInstanceOf($expectedTypeClass, $type);
        $type->getImage();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags.iter().any(
            |d| message_text(&d.message).contains("could not be resolved")
                && message_text(&d.message).contains("getImage")
        ),
        "assertInstanceOf must narrow via a variable holding a ::class literal, got: {diags:?}",
    );
}

/// A concrete `ArrayAccess::offsetGet()` override must win over the
/// interface stub's own `@return TValue` docblock when the implementer
/// declares no generics at all (`implements \ArrayAccess` with no
/// `@implements ArrayAccess<TKey, TValue>`). `ArrayAccess`'s `TValue` is
/// never bound in that case, and it must fall back to its bound (`mixed`)
/// rather than leaking through the interface-enrichment pass as if it
/// were a real, unresolvable class named "TValue".
#[test]
fn array_access_concrete_offset_get_override_wins_over_interface_stub() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
class Pen {
    public function write(): void {}
}

class PlainArrayAccess implements \ArrayAccess {
    /** @var Pen[] */
    private array $items = [];
    public function offsetExists(mixed $offset): bool { return isset($this->items[$offset]); }
    public function offsetGet(mixed $offset): Pen { return $this->items[$offset] ?? new Pen(); }
    public function offsetSet(mixed $offset, mixed $value): void { $this->items[$offset] = $value; }
    public function offsetUnset(mixed $offset): void { unset($this->items[$offset]); }
}

function test(): void {
    $pens = new PlainArrayAccess();
    $pens[0]->write();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "PlainArrayAccess::offsetGet()'s own `Pen` return type must win over \
         ArrayAccess's unbound `TValue` docblock, got: {diags:?}",
    );
}

/// An array read on a subclass of a generic class goes through the
/// subclass's own `offsetGet()`, even when the subclass never binds the
/// parent's template parameters with `@extends`.
#[test]
fn array_object_subclass_offset_get_override_types_array_read() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
class InstalledPackage {
    public string $path = '';
}

final class InstalledPackagesList extends \ArrayObject {
    public function offsetGet(mixed $key): ?InstalledPackage { return null; }
}

function test(InstalledPackagesList $list): void {
    echo $list['drupal/sub-module']->path;
    $direct = $list->offsetGet('drupal/sub-module');
    echo $direct;
    $package = $list['drupal/sub-module'];
    echo $package;
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "the subclass's `offsetGet()` must type the array read, got: {diags:?}",
    );
    for variable in ["$direct", "$package"] {
        let hover = crate::common::hover_last(&backend, text, variable);
        assert!(
            hover.contains("InstalledPackage|null") || hover.contains("?InstalledPackage"),
            "{variable} must resolve to ?InstalledPackage, got: {hover}",
        );
    }
}

/// A variable holding a `::class` literal that is assigned *inside a braced
/// block* (e.g. a `foreach (...) { $cls = Wanted::class; ... }` body) must
/// still resolve for `assertInstanceOf` narrowing.  This is the PHPUnit
/// data-provider loop shape: assign the expected class in the loop body, then
/// assert the subject against it and call a method on the narrowed subject.
#[test]
fn assert_narrows_via_variable_class_string_assigned_in_foreach_body() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Wanted {
    public function getImage(): string { return ''; }
}
class BaseAssert {
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert =ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, mixed $actual): void {}
}
class ParserTest extends BaseAssert {
    public function testTypedProperties(array $declarations, array $items): void {
        foreach ($items as $index => $expected) {
            $expectedTypeClass = $expected[2] ?? Wanted::class;
            [$type, $variable] = $declarations[$index];
            static::assertInstanceOf(
                $expectedTypeClass,
                $type,
                "message"
            );
            $type->getImage();
        }
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags.iter().any(
            |d| message_text(&d.message).contains("could not be resolved")
                && message_text(&d.message).contains("getImage")
        ),
        "assertInstanceOf must narrow via a variable assigned a ::class literal inside \
         a foreach body, got: {diags:?}",
    );
}

/// The expected-class argument to `assertInstanceOf` may be list-destructured
/// out of a foreach source array (the PHPUnit data-provider loop shape):
/// `[$a, $b, $expectedTypeClass] = $expected;` where `$expected` iterates
/// `$items = [[..., ..., Wanted::class]]`.  The destructured variable holds a
/// `class-string<Wanted>` value, so the assert must narrow the subject to
/// `Wanted` and calling a method on it must not emit an unresolved-member
/// diagnostic.
#[test]
fn assert_narrows_via_variable_class_string_list_destructured_from_foreach() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Wanted {
    public function getImage(): string { return ''; }
}
class BaseAssert {
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert =ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, mixed $actual): void {}
}
class ParserTest extends BaseAssert {
    public function testTypedProperties(array $declarations): void {
        $items = [
            ['null|int|float', '$number', Wanted::class],
        ];
        foreach ($items as $index => $expected) {
            [$expectedType, $expectedVariable, $expectedTypeClass] = $expected;
            [$type, $variable] = $declarations[$index];
            static::assertInstanceOf(
                $expectedTypeClass,
                $type,
                "message"
            );
            $type->getImage();
        }
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags.iter().any(
            |d| message_text(&d.message).contains("could not be resolved")
                && message_text(&d.message).contains("getImage")
        ),
        "assertInstanceOf must narrow via a variable list-destructured from a foreach \
         source array, got: {diags:?}",
    );
}

/// An exact-type assertion `@phpstan-assert =Type $x` must not emit a
/// bogus `Class =Type not found` diagnostic on the docblock.
#[test]
fn exact_type_assertion_prefix_does_not_emit_unknown_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foobar {
    public function fooMethod(): void {}
}
class Asserter {
    /**
     * @phpstan-assert =Foobar $actual
     */
    public function assertIsFoobar(object $actual): void {}
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("=Foobar")),
        "No unknown-class diagnostic expected for the `=` exact-type prefix, got: {diags:?}",
    );
}

/// Members accessed BEFORE the assert should still be diagnosed when
/// they don't exist on the pre-assert type.
#[test]
fn scope_cache_still_flags_unknown_member_before_assert() {
    let backend = create_test_backend();
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public function baseMethod(): void {}
}
class Child extends Base {
    public function childMethod(): void {}
}
class Handler {
    public function handle(Base $item): void {
        $item->childMethod();
        assert($item instanceof Child);
        $item->childMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let child_diags: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("childMethod"))
        .collect();
    assert_eq!(
        child_diags.len(),
        1,
        "Expected exactly 1 diagnostic for 'childMethod' (the pre-assert access), got: {:?}",
        child_diags
    );
}

/// Verify that `assert($x instanceof self)` inside a `final` class
/// with modifiers (which shifts the class span) resolves correctly.
#[test]
fn scope_cache_assert_instanceof_self_final_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class BaseFoo {
    public function baseOp(): void {}
}
final class ConcreteFoo extends BaseFoo {
    public function concreteOp(): void {}
    public function compare(BaseFoo $other): bool {
        assert($other instanceof self);
        return $other->concreteOp() !== null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("concreteOp")),
        "No diagnostic expected for 'concreteOp' after assert instanceof self in final class, got: {:?}",
        diags
    );
}

/// `assert(!$x instanceof Foo)` — negated instanceof should exclude the
/// type, not include it.
#[test]
fn scope_cache_assert_negated_instanceof_excludes_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Alpha {
    public function alphaMethod(): void {}
}
class Beta extends Alpha {
    public function betaMethod(): void {}
}
class Tester {
    public function run(): void {
        $x = random_int(0,1) ? new Alpha() : new Beta();
        assert(!$x instanceof Beta);
        $x->alphaMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("alphaMethod")),
        "No diagnostic expected for 'alphaMethod' after assert negated instanceof, got: {:?}",
        diags
    );
}

/// Instanceof narrowing inside an `if` condition should narrow the
/// variable in the then-branch for the scope cache path.
#[test]
fn scope_cache_if_instanceof_narrows_in_then_branch() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Shape {
    public function area(): float { return 0.0; }
}
class Circle extends Shape {
    public function radius(): float { return 1.0; }
}
class Renderer {
    public function draw(Shape $s): void {
        if ($s instanceof Circle) {
            $s->radius();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("radius")),
        "No diagnostic expected for 'radius' inside if-instanceof branch, got: {:?}",
        diags
    );
}

/// Short-circuit narrowing: the right operand of `||` executes only
/// when the left is false, so `!$s instanceof Circle || $s->radius()`
/// sees `$s` narrowed to `Circle` in the right operand.
#[test]
fn scope_cache_or_short_circuit_narrows_right_operand() {
    let backend = create_test_backend();
    let uri = "file:///test_or_shortcircuit.php";
    let text = r#"<?php
class Shape {
    public function area(): float { return 0.0; }
}
class Circle extends Shape {
    public function radius(): float { return 1.0; }
}
class Renderer {
    public function draw(Shape $s): void {
        if (!$s instanceof Circle || $s->radius() > 0.0) {
            return;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("radius")),
        "No diagnostic expected for 'radius' in the right operand of ||, got: {:?}",
        diags
    );
}

/// Short-circuit narrowing mirror: the right operand of `&&` executes
/// only when the left is true, so `$s instanceof Circle && $s->radius()`
/// sees `$s` narrowed to `Circle` in the right operand.
#[test]
fn scope_cache_and_short_circuit_narrows_right_operand() {
    let backend = create_test_backend();
    let uri = "file:///test_and_shortcircuit.php";
    let text = r#"<?php
class Shape {
    public function area(): float { return 0.0; }
}
class Circle extends Shape {
    public function radius(): float { return 1.0; }
}
class Renderer {
    public function draw(Shape $s): void {
        if ($s instanceof Circle && $s->radius() > 0.0) {
            return;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("radius")),
        "No diagnostic expected for 'radius' in the right operand of &&, got: {:?}",
        diags
    );
}

/// Nested `&&` inside the right operand of `||`: the inner `&&` chain
/// narrows independently on top of the outer short-circuit context.
/// `$node !== $other || ($s instanceof Circle && !$s->radius())` narrows
/// `$s` to `Circle` for the `$s->radius()` access.
#[test]
fn scope_cache_and_chain_inside_or_narrows() {
    let backend = create_test_backend();
    let uri = "file:///test_and_in_or.php";
    let text = r#"<?php
class Shape {
    public function area(): float { return 0.0; }
}
class Circle extends Shape {
    public function radius(): float { return 1.0; }
}
class Renderer {
    public function draw(Shape $s, int $node, int $other): bool {
        return $node !== $other
            || ($s instanceof Circle && $s->radius() > 0.0);
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("radius")),
        "No diagnostic expected for 'radius' in nested && inside ||, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Forward walker scope cache — top-level code
// ═══════════════════════════════════════════════════════════════════════════

/// Variables assigned in top-level code (outside any function or class body)
/// should be tracked by the forward walker's scope cache so that member
/// accesses on those variables resolve without falling through to the
/// backward scanner.
#[test]
fn scope_cache_top_level_variable_assignment() {
    let backend = create_test_backend();
    let uri = "file:///test_top_level.php";
    let text = r#"<?php
class Logger {
    public function info(string $msg): void {}
    public function warning(string $msg): void {}
}

$logger = new Logger();
$logger->info('hello');
$logger->warning('watch out');
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Expected no unknown_member diagnostics for top-level $logger->info()/warning(), got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Top-level code with an if-statement should still track variable types
/// across branches so that member accesses after the if resolve correctly.
#[test]
fn scope_cache_top_level_if_then_access() {
    let backend = create_test_backend();
    let uri = "file:///test_top_level_if.php";
    let text = r#"<?php
class Config {
    public function get(string $key): string { return ''; }
}

$config = new Config();
if (true) {
    $config->get('key');
}
$config->get('other');
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Expected no unknown_member diagnostics for top-level $config->get(), got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Top-level foreach should bind the value variable so that member
/// accesses inside the loop body resolve from the scope cache.
#[test]
fn scope_cache_top_level_foreach() {
    let backend = create_test_backend();
    let uri = "file:///test_top_level_foreach.php";
    let text = r#"<?php
class Item {
    public function getName(): string { return ''; }
}

/** @var list<Item> $items */
$items = [];
foreach ($items as $item) {
    $item->getName();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Expected no unknown_member diagnostics for top-level foreach $item->getName(), got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Forward walker scope cache — foreach over method call result
// ═══════════════════════════════════════════════════════════════════════════

/// When iterating over a method call result like `$this->getItems()`,
/// the forward walker should resolve the expression through the full
/// resolver pipeline (subject-based resolution) so that the foreach
/// value variable gets the correct element type.
#[test]
fn scope_cache_foreach_over_method_call_result() {
    let backend = create_test_backend();
    let uri = "file:///test_foreach_method.php";
    let text = r#"<?php
class Product {
    public function getTitle(): string { return ''; }
}
class Catalog {
    /** @return list<Product> */
    public function getProducts(): array { return []; }

    public function display(): void {
        foreach ($this->getProducts() as $product) {
            $product->getTitle();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Expected no unknown_member for $product->getTitle() in foreach over method call, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Foreach over a static method call should also resolve the value
/// variable type through the subject pipeline.
#[test]
fn scope_cache_foreach_over_static_method_call() {
    let backend = create_test_backend();
    let uri = "file:///test_foreach_static.php";
    let text = r#"<?php
class User {
    public function getEmail(): string { return ''; }
}
class UserRepository {
    /** @return list<User> */
    public static function findAll(): array { return []; }
}
class Report {
    public function generate(): void {
        foreach (UserRepository::findAll() as $user) {
            $user->getEmail();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Expected no unknown_member for $user->getEmail() in foreach over static call, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Forward walker scope cache — pass-by-ref in if-conditions
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn scope_cache_pass_by_ref_in_if_condition_preg_match() {
    let backend = create_test_backend();
    let uri = "file:///test_preg_match_if.php";
    let text = r#"<?php
class MatchResult {
    /** @return array<string> */
    public static function fromMatches(array $matches): self { return new self(); }
    public function getGroup(): string { return ''; }
}

class Parser {
    public function parse(string $input): ?MatchResult {
        if (preg_match('/(\d+)/', $input, $matches) === 1) {
            $result = MatchResult::fromMatches($matches);
            $result->getGroup();
        }
        return null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Pass-by-ref $matches from preg_match in if-condition should be in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn scope_cache_pass_by_ref_in_if_condition_with_comparison() {
    let backend = create_test_backend();
    let uri = "file:///test_preg_match_cmp.php";
    let text = r#"<?php
class Extractor {
    public function extract(string $text): ?int {
        if (preg_match_all('/\d+/', $text, $matches) >= 1) {
            return count($matches[0]);
        }
        return null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Pass-by-ref $matches from preg_match_all in comparison condition should be in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn scope_cache_pass_by_ref_in_while_condition() {
    let backend = create_test_backend();
    let uri = "file:///test_preg_match_while.php";
    let text = r#"<?php
class TokenCollector {
    /** @var list<string> */
    private array $tokens = [];
    public function collect(string $input): void {
        $offset = 0;
        while (preg_match('/\w+/', $input, $matches, 0, $offset) === 1) {
            $this->tokens[] = $matches[0];
            $offset += strlen($matches[0]);
        }
    }
    /** @return list<string> */
    public function getTokens(): array { return $this->tokens; }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Pass-by-ref $matches from preg_match in while-condition should be in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn scope_cache_pass_by_ref_parse_str_expression_statement() {
    let backend = create_test_backend();
    let uri = "file:///test_parse_str.php";
    let text = r#"<?php
class QueryParser {
    public function parse(string $queryString): int {
        parse_str($queryString, $params);
        return count($params);
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Pass-by-ref $params from parse_str should be in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Forward walker scope cache — superglobal seeding
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn scope_cache_superglobal_server_in_function() {
    let backend = create_test_backend();
    let uri = "file:///test_superglobal.php";
    // $_SERVER is a superglobal — accessing it should not cause unknown
    // member diagnostics on variables assigned from it.
    let text = r#"<?php
class RequestInfo {
    public static function fromServer(string $key): self { return new self(); }
    public function getValue(): string { return ''; }
}

function getHost(): string {
    $host = $_SERVER['HTTP_HOST'] ?? 'localhost';
    return is_string($host) ? $host : 'localhost';
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Superglobal $_SERVER should be seeded in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Forward walker scope cache — pass-by-ref on method/static calls
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn scope_cache_pass_by_ref_method_call() {
    let backend = create_test_backend();
    let uri = "file:///test_pass_by_ref_method.php";
    let text = r#"<?php
class DataStore {
    /** @param array &$output */
    public function exportTo(string $key, array &$output): void {}
}

class Processor {
    public function run(DataStore $store): int {
        $store->exportTo('items', $results);
        return count($results);
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Pass-by-ref $results from method call should be in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn scope_cache_pass_by_ref_static_method_call() {
    let backend = create_test_backend();
    let uri = "file:///test_pass_by_ref_static.php";
    let text = r#"<?php
class Registry {
    /** @param array &$entries */
    public static function dump(array &$entries): void {}
}

class Reporter {
    public function report(): int {
        Registry::dump($entries);
        return count($entries);
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Pass-by-ref $entries from static method call should be in scope. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// Forward walker scope cache: subject pipeline fallback for RHS resolution.

#[test]
fn scope_cache_method_call_rhs_via_subject_fallback() {
    let backend = create_test_backend();
    let uri = "file:///test_rhs_subject_method.php";
    let text = r#"<?php
class OrderItem {
    public function getProduct(): Product { return new Product(); }
}

class Product {
    public function getName(): string { return ''; }
}

class OrderProcessor {
    public function process(OrderItem $item): string {
        $product = $item->getProduct();
        return $product->getName();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Method call RHS should resolve via subject pipeline. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn scope_cache_static_call_rhs_via_subject_fallback() {
    let backend = create_test_backend();
    let uri = "file:///test_rhs_subject_static.php";
    let text = r#"<?php
class Config {
    public static function load(): Settings { return new Settings(); }
}

class Settings {
    public function getValue(): string { return ''; }
}

class App {
    public function run(): string {
        $settings = Config::load();
        return $settings->getValue();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Static call RHS should resolve via subject pipeline. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn scope_cache_chained_method_call_rhs_via_subject_fallback() {
    let backend = create_test_backend();
    let uri = "file:///test_rhs_subject_chain.php";
    let text = r#"<?php
class Connection {
    public function query(): QueryBuilder { return new QueryBuilder(); }
}

class QueryBuilder {
    public function where(string $col, string $val): self { return $this; }
    public function first(): ?Record { return null; }
}

class Record {
    public function getId(): int { return 0; }
}

class Repository {
    public function find(Connection $db): ?int {
        $builder = $db->query()->where('status', 'active');
        $record = $builder->first();
        if ($record !== null) {
            return $record->getId();
        }
        return null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Chained method call RHS should resolve via subject pipeline. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// When a cross-file class has `@phpstan-assert-if-false self<true> $this`
/// on a method (e.g. `Decimal::isZero()`), a guard clause like
/// `if ($var->isZero()) { return null; }` triggers inverse assert
/// narrowing.  The `self` in the assertion type must resolve against
/// the *declaring* class (`Decimal`), not the *enclosing* class
/// (`Monetary`).  Previously, `self` was passed to
/// `apply_instanceof_inclusion` unresolved and the narrowing engine
/// resolved it against `current_class` (the enclosing class), replacing
/// the variable's type with the wrong class.
#[test]
fn scope_cache_phpstan_assert_if_false_self_resolves_against_declaring_class() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Decimal.php",
            r#"<?php
namespace App;

class Decimal {
    public function sub(Decimal $other): self { return $this; }
    public function div(Decimal $other): self { return $this; }
    public function mul(Decimal $other): self { return $this; }
    public function toFloat(): float { return 0.0; }

    /** @phpstan-assert-if-false self<true> $this */
    public function isZero(): bool { return false; }
}
"#,
        )],
    );

    // The guard clause `if ($denominator->isZero()) { return null; }`
    // triggers inverse @phpstan-assert-if-false narrowing on $denominator.
    // The assertion type `self<true>` must resolve to `Decimal<true>`,
    // not `Monetary<true>`.
    let uri = "file:///test_assert_self.php";
    let text = r#"<?php
use App\Decimal;

class Monetary {
    public function calcFraction(Decimal $net, Decimal $supplierPrice): ?float {
        $denominator = $net->mul($supplierPrice);
        if ($denominator->isZero()) {
            return null;
        }
        return $denominator->sub($supplierPrice)->div($denominator)->toFloat();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "phpstan-assert-if-false with `self` type should resolve against declaring class, not enclosing class. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Same pattern but without the guard clause — plain fluent chain on a
/// cross-file parameter with `self` return type.  Ensures the basic
/// resolution works even without assert narrowing.
#[test]
fn scope_cache_self_return_type_cross_file_fluent_chain() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Decimal.php",
            r#"<?php
namespace App;

class Decimal {
    public function sub(Decimal $other): self { return $this; }
    public function div(Decimal $other): self { return $this; }
    public function toFloat(): float { return 0.0; }
}
"#,
        )],
    );

    let uri = "file:///test_self_chain.php";
    let text = r#"<?php
use App\Decimal;

class Monetary {
    public function calcFraction(Decimal $denominator, Decimal $supplierPrice): float {
        return $denominator->sub($supplierPrice)->div($denominator)->toFloat();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "self return type on cross-file parameter should resolve correctly. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Same-name class in different namespace should not shadow parent (GH-87)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_false_positive_when_same_name_class_exists_in_namespace() {
    let backend = create_test_backend_with_exception_stubs();
    let uri = "file:///test.php";
    // Adding `Test\Exception` should not affect `MyException extends \Exception`.
    // The `\Exception` FQN explicitly refers to the global Exception class,
    // so `getMessage()` (inherited from global Exception) must still resolve.
    let text = r#"<?php
namespace Test;

class Exception extends \Exception {}

class MyException extends \Exception {}

class Consumer {
    public function run(): void {
        try {
            throw new MyException("foobards");
        } catch (MyException $e) {
            echo $e->getMessage();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "getMessage() is inherited from \\Exception — no diagnostic expected, got: {:?}",
        diags
    );
}

#[test]
fn no_false_positive_when_same_name_class_exists_in_namespace_scope_cache() {
    let backend = create_test_backend_with_exception_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Test;

class Exception extends \Exception {}

class MyException extends \Exception {}

class Consumer {
    public function run(): void {
        try {
            throw new MyException("foobards");
        } catch (MyException $e) {
            echo $e->getMessage();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "getMessage() is inherited from \\Exception — no diagnostic expected (scope cache path), got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Use-map import must take priority over global-namespace stub class
// ═══════════════════════════════════════════════════════════════════════════

/// When a file has `use Some\Namespaced\Event;` and calls `Event::listen()`,
/// the `@method static` on the imported class must be found — not shadowed
/// by a global-namespace stub class with the same short name (e.g. the PECL
/// `Event` extension stub).
#[test]
fn use_import_takes_priority_over_global_stub_with_same_short_name() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Facades/Event.php",
            r#"<?php
namespace App\Facades;

/**
 * @method static void listen(string $event, callable $listener)
 * @method static void dispatch(string $event)
 */
class Event {
    public static function __callStatic(string $name, array $arguments): mixed { return null; }
}
"#,
        )],
    );

    // Register a global-namespace class named "Event" (simulating a stub
    // like the PECL event extension) that does NOT have `listen`/`dispatch`.
    let stub_uri = "file:///stub_event.php";
    let stub_text = r#"<?php
class Event {
    public function fd(): int { return 0; }
}
"#;
    backend.update_ast(stub_uri, stub_text);

    // The user file imports the Facade and calls a @method static method.
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App\Services;

use App\Facades\Event;

class MyService {
    public function run(): void {
        Event::listen('foo', function () {});
        Event::dispatch('bar');
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Use-imported Facade @method static should resolve, not shadow by global stub. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// merge_branch must not let `mixed` subsume narrowed class types
// ═══════════════════════════════════════════════════════════════════════════

/// After `assert($data instanceof \stdClass)`, inserting any `if` block
/// (even `if (true) {}`) before a member access must not cause `$data`
/// to lose its narrowed type.  The branch merge used to let `mixed`
/// (from the pre-narrowed scope) subsume `stdClass`.
#[test]
fn assert_instanceof_survives_if_block_merge() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Test {
    public function handle(string $raw): void {
        $data = json_decode($raw);
        assert($data instanceof \stdClass);

        if (true) {
        }

        if (!is_string($data->status)) {
            throw new \RuntimeException('bad');
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "assert instanceof should survive branch merge; $data->status should resolve. Got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Conditional return types — redirect() helper
// ═══════════════════════════════════════════════════════════════════════════

/// `redirect($to)` has `@return ($to is null ? Redirector : RedirectResponse)`.
/// When called with a non-null argument (including string concatenation),
/// the return type must resolve to `RedirectResponse`, which carries `with()`
/// and `withErrors()`.  No `unknown_member` diagnostic should fire.
#[test]
fn redirect_with_concat_arg_resolves_to_redirect_response() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload":{"psr-4":{"App\\":"/src/"}}}"#,
        &[
            (
                "helpers.php",
                r#"<?php
namespace {
    use Illuminate\Routing\Redirector;
    use Illuminate\Http\RedirectResponse;

    /**
     * @return ($to is null ? \Illuminate\Routing\Redirector : \Illuminate\Http\RedirectResponse)
     */
    function redirect(?string $to = null): Redirector|RedirectResponse
    {
        return new RedirectResponse();
    }
}
"#,
            ),
            (
                "src/Routing/Redirector.php",
                r#"<?php
namespace Illuminate\Routing;
class Redirector {}
"#,
            ),
            (
                "src/Http/RedirectResponse.php",
                r#"<?php
namespace Illuminate\Http;
class RedirectResponse {
    public function with(string $key, mixed $value = null): static {}
    public function withErrors(mixed $provider, string $key = 'default'): static {}
}
"#,
            ),
            (
                "src/Controller.php",
                r#"<?php
namespace App;
class Customer { public int $id = 0; }
class MyController {
    public function action(Customer $customer): void {
        // String concatenation arg — must resolve to RedirectResponse.
        redirect('/users/' . $customer->id . '#tab')->with('msg', 'ok');
        redirect('/users/' . $customer->id)->withErrors(['e']);
        // Assigned form works too (baseline sanity check).
        $r = redirect('/users/' . $customer->id);
        $r->with('msg', 'ok');
    }
}
"#,
            ),
        ],
    );

    let uri = "file:///src/Controller.php";
    let content =
        std::fs::read_to_string(std::path::Path::new(_dir.path()).join("src/Controller.php"))
            .unwrap();
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, &content);
    let with_diags: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("with")
                || message_text(&d.message).contains("withErrors")
        })
        .collect();
    assert!(
        with_diags.is_empty(),
        "redirect()->with()/withErrors() should resolve to RedirectResponse. Got: {:?}",
        with_diags
    );
}

#[test]
fn url_helper_selects_generator_or_string_from_the_path_argument() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let php = r#"<?php
interface UrlGenerator {
    public function current(): string;
}

/**
 * @return ($path is null ? UrlGenerator : string)
 */
function url(?string $path = null, mixed $parameters = [], ?bool $secure = null): UrlGenerator|string {}

/**
 * @template T
 * @param T $value
 * @return T
 */
function identity(mixed $value): mixed {}

function test(int $id): void {
    // Omitted and explicitly null paths return the generator.
    url()->current();
    url(null)->current();
    url(path: null)->current();
    url(parameters: [])->current();
    url(secure: true, parameters: [])->current();

    // Every non-null path form returns a string, so member access is invalid.
    url('/login')->current();
    url(path: '/login')->current();
    url(parameters: [], path: '/login')->current();
    url('/users/' . $id)->current();
    identity(url('/login'))->current();

    // The assignment path uses the AST/RHS resolver and must agree.
    $login = url('/login');
    $login->current();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, php);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|diag| {
            diag.code
                .as_ref()
                .is_some_and(|code| matches!(code, Code::String(s) if s == "scalar_member_access"))
        })
        .collect();
    assert_eq!(
        scalar_diags.len(),
        6,
        "only non-null path results should be strings, got: {:?}",
        diags
    );
    assert!(
        scalar_diags
            .iter()
            .all(|diag| message_text(&diag.message).contains("string")
                && message_text(&diag.message).contains("current")),
        "each invalid access should identify the selected string branch, got: {:?}",
        scalar_diags
    );
    assert_eq!(
        diags.len(),
        scalar_diags.len(),
        "generator results should resolve without unknown or unresolved member diagnostics, got: {diags:?}"
    );
}

/// The arguments of a call whose member is accessed keep their `...`, so an
/// unpacked array is matched to the parameters rather than passed whole.
#[test]
fn an_unpacked_argument_decides_the_receiver_of_a_member_access() {
    let backend = create_test_backend();
    let php = r#"<?php
interface UrlGenerator {
    public function current(): string;
}

/** @return ($path is null ? UrlGenerator : string) */
function url(?string $path = null, mixed $parameters = []): UrlGenerator|string {}

/** @param list<string> $list */
function test(array $list): void {
    url(...[])->current();
    url(...['parameters' => []])->current();
    url(...$list)->current();
    url(...['/login'])->current();
    url(...['path' => '/login'])->current();
}
"#;
    let lines: Vec<u32> = unknown_member_diagnostics(&backend, "file:///test.php", php)
        .iter()
        .map(|diag| diag.range.start.line)
        .collect();
    assert_eq!(lines, [13, 14]);
}

/// An operator expression in the last argument is still an argument: the
/// condition is decided by its type, not by the parameter's default.
#[test]
fn an_operator_expression_decides_the_receiver_of_a_member_access() {
    let backend = create_test_backend();
    let php = r#"<?php
class A { public function a(): void {} }
class B { public function b(): void {} }

/** @return ($b is null ? A : B) */
function pick(string $a, ?string $b = null): A|B {}
/** @return ($b is int ? A : B) */
function kind(string $a, mixed $b = 1): A|B {}

function test(string $s, int $n, float $f, bool $q): void {
    pick('a')->a();
    pick('a', 'x' . $s)->b();
    pick('a', (string) $n)->b();
    pick('a', "x$s")->b();
    pick('a', match (true) { default => 'x' })->b();
    kind('a', -1)->a();
    kind('a', ($n + 1) * 2)->a();
    kind('a', (int) $s)->a();
    kind('a', $n <=> 2)->a();
    kind('a', $f * 2)->b();
    kind('a', !$q)->b();
    kind('a', $n > 1 && $q)->b();
    kind('a', $s . 'x' === 'yx')->b();
    kind('a', 'x' . match (true) { default => 'x' })->b();
    kind('a', "$s")->b();
    kind('a', $s . 'x')->a();
    pick('a', $s . 'x')->a();
}
"#;
    let lines: Vec<u32> = unknown_member_diagnostics(&backend, "file:///test.php", php)
        .iter()
        .map(|diag| diag.range.start.line)
        .collect();
    assert_eq!(lines, [25, 26]);
}

/// A ternary or `??` in an argument is the value of either operand, and the
/// condition is decided by both.
#[test]
fn a_branching_argument_decides_the_receiver_of_a_member_access() {
    let backend = create_test_backend();
    let php = r#"<?php
class A { public function a(): void {} }
class B { public function b(): void {} }

/** @return ($b is null ? A : B) */
function pick(string $a, ?string $b = null): A|B {}
/**
 * @template T
 * @param T $value
 * @return T
 */
function same(mixed $value): mixed {}
/**
 * @template T of object
 * @param class-string<T>|null $class
 * @return T
 */
function build(?string $class): object {}

function test(bool $flag, string $name, ?string $maybe, A|B $either): void {
    pick('a', $flag ? $name : null)->a();
    pick('a', $flag ? $name : null)->b();
    pick('a', $flag ? null : $name)->b();
    pick('a', $flag ? unknown() : null)->b();
    pick('a', $maybe ?? null)->a();
    pick('a', unknown() ?? null)->b();
    pick('a', $maybe ?? 'x')->b();
    pick('a', $maybe ?: 'x')->b();
    pick('a', $maybe ?? throw new Exception())->b();
    pick('a', $flag ? $name : ($maybe ?? 'x'))->b();
    pick('a', match (true) { default => 'x' } ? 'x' : 'y')->b();
    pick('a', match (true) { default => 'x' } . 'x')->b();
    same($flag ? new A() : new B())->b();
    same($either instanceof A ? $either : new A())->a();
    build($flag ? A::class : null)->a();
    build($flag ? A::class : B::class)->b();
    pick('a', $maybe ?? 'x')->c();
    pick('a', $flag ? $name : 'x')->a();
    pick('a', $maybe ?: 'x')->a();
    pick('a', $flag ? null : null)->b();
    build($flag ? A::class : null)->b();
}
"#;
    let found: Vec<(u32, String)> = unknown_member_diagnostics(&backend, "file:///test.php", php)
        .into_iter()
        .map(|diag| {
            (
                diag.range.start.line,
                message_text(&diag.message).to_string(),
            )
        })
        .collect();
    let lines: Vec<u32> = found.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [36, 37, 38, 39, 40], "{found:?}");
    assert_eq!(found[0].1, "Method B::c() not found");
}

/// A callback whose body is a ternary returns what either branch gives, read
/// as the condition narrowed it.
#[test]
fn a_ternary_callback_body_binds_through_a_member_access() {
    let backend = create_test_backend();
    let php = r#"<?php
class A { public function a(): void {} }
class B { public function b(): void {} }

/**
 * @template T
 * @param callable(): T $callback
 * @return T
 */
function call(callable $callback): mixed {}

function test(A|B $either, bool $flag): void {
    call(fn() => $either instanceof A ? $either : new A())->a();
    call(fn() => $flag ? new A() : new B())->b();
    call(fn() => isset($either) ? new A() : new A())->a();
    call(fn() => match (true) { default => $flag } ? new A() : new A())->a();
    call(fn() => $either instanceof A ? $either : new A())->b();
}
"#;
    let found: Vec<(u32, String)> = unknown_member_diagnostics(&backend, "file:///test.php", php)
        .into_iter()
        .map(|diag| {
            (
                diag.range.start.line,
                message_text(&diag.message).to_string(),
            )
        })
        .collect();
    let lines: Vec<u32> = found.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, [16], "{found:?}");
}

/// A `class-string<T>` parameter with a class name for its default states the
/// return type of the argument-less call, and the conditional such a
/// signature reads as answers `mixed` for that call. The default is the more
/// precise of the two, so a branch that collapses to bare `mixed` must not
/// stand in its way.
#[test]
fn a_class_string_helpers_default_types_its_argument_less_call() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let php = r#"<?php
class Application {
    public function basePath(string $path = ''): string { return $path; }
}

class Mailer {
    public function send(): void {}
}

/**
 * @template T of object
 * @param class-string<T> $name
 * @return T
 */
function app(string $name = Application::class): object {}

function test(): void {
    app()->basePath('/tmp');
    app(Mailer::class)->send();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, php);
    assert!(
        diags.is_empty(),
        "the parameter default and an explicit class-string should both resolve, got: {diags:?}"
    );
}

// ─── Issue #168: instanceof narrowing must not leak into elseif body ────────

#[test]
fn no_false_unknown_member_in_elseif_after_instanceof() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let php = r#"<?php
class KnownDateLike {
    public function format(): string { return 'formatted'; }
}

function formatDateLike(object $value): string {
    if ($value instanceof KnownDateLike) {
        $value = $value->format();
    } elseif (is_callable([$value, 'getTime'])) {
        $value = (string) $value->getTime();
    }

    return (string) $value;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, php);
    assert!(
        diags.is_empty(),
        "instanceof narrowing from if-branch must not leak into elseif (issue #168): {:?}",
        diags
    );
}

// ─── Reassignment in if-branch must not leak into the elseif *condition* ────

#[test]
fn no_false_unknown_member_in_elseif_condition_after_reassign() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    // The then-branch reassigns `$value` to a type without `format()`.  A
    // member access in the following elseif *condition* must resolve
    // `$value` against the clean pre-branch scope (where it is still
    // `HasFormat`), not the leaked then-branch type.  This exercises the
    // scope snapshot recorded at the elseif condition boundary — the body
    // snapshots recorded by the forward walker do not cover the condition.
    let php = r#"<?php
class HasFormat {
    public function format(): string { return 'formatted'; }
}
class NoFormat {
    public function other(): string { return 'other'; }
}

function test(HasFormat $value, bool $flag): string {
    if ($flag) {
        $value = new NoFormat();
    } elseif ($value->format() === 'x') {
        return 'a';
    }

    return 'b';
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, php);
    assert!(
        diags.is_empty(),
        "reassignment in if-branch must not leak into the elseif condition: {:?}",
        diags
    );
}

#[test]
fn enum_name_and_value_properties_are_known() {
    // Every enum exposes a readonly `name` property, and backed enums also
    // expose a `value` property. Neither should be flagged as unknown.
    let backend = create_test_backend();
    let uri = "file:///enum_props.php";
    let php = r#"<?php
enum Suit: string {
    case Hearts = 'H';
    case Spades = 'S';
}

enum Direction {
    case North;
    case South;
}

function backed(Suit $s): string {
    return $s->value . $s->name;
}

function pure(Direction $d): string {
    return $d->name;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, php);
    assert!(
        diags.is_empty(),
        "enum ->name and backed enum ->value must not be flagged unknown: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Ternary condition narrows property / method-call subjects
// ═══════════════════════════════════════════════════════════════════════════

/// `$this->node instanceof Foo ? $this->node->fooMethod() : null` must
/// narrow the `$this->node` property to `Foo` inside the then-branch, so
/// that a method only declared on `Foo` is not flagged as unknown on the
/// declared property type.
#[test]
fn ternary_instanceof_narrows_property_subject() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Node {}
class Artifact implements Node {
    public function getCompilationUnit(): string { return ''; }
}
class AbstractNode {
    private Node $node;
    public function getCompilationUnit(): ?string {
        return $this->node instanceof Artifact
            ? $this->node->getCompilationUnit()
            : null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getCompilationUnit")),
        "No diagnostic expected for 'getCompilationUnit' inside the ternary then-branch, got: {:?}",
        diags
    );
}

/// The type of a ternary whose then-branch narrows a property must be the
/// union of both branches, not just the else-branch.  Here the assigned
/// variable should be `string|null`, so a later truthy-guarded member
/// access must not report member access on `null`.
#[test]
fn ternary_property_narrowing_does_not_collapse_to_else_branch() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Node {}
class CompilationUnit {
    public function getFileName(): string { return ''; }
}
class Artifact implements Node {
    public function getCompilationUnit(): CompilationUnit { return new CompilationUnit(); }
}
class AbstractNode {
    private Node $node;
    public function getFileName(): ?string {
        $unit = $this->node instanceof Artifact
            ? $this->node->getCompilationUnit()
            : null;
        return $unit
            ? $unit->getFileName()
            : null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Ternary result must be CompilationUnit|null (not just null), so 'getFileName' must not be flagged, got: {:?}",
        diags
    );
}

/// A nullable method-call subject inside a truthy ternary condition is
/// narrowed to its non-null type in the then-branch, so a member declared
/// on that type is not flagged.
#[test]
fn ternary_truthy_narrows_method_call_subject() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class User {
    public int $id = 1;
}
class Request {
    public function user(): ?User { return new User(); }
}
class Handler {
    public function handle(Request $request): ?int {
        return $request->user()
            ? $request->user()->id
            : null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Nullable method-call subject narrowed to User in ternary then-branch; 'id' must not be flagged, got: {:?}",
        diags
    );
}

/// Guard against over-narrowing: a genuinely missing member inside the
/// ternary then-branch must still be flagged after narrowing.
#[test]
fn ternary_instanceof_still_flags_missing_member() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Node {}
class Artifact implements Node {
    public function realMethod(): string { return ''; }
}
class AbstractNode {
    private Node $node;
    public function run(): ?string {
        return $this->node instanceof Artifact
            ? $this->node->missingMethod()
            : null;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missingMethod")),
        "A missing method on the narrowed type must still be flagged, got: {:?}",
        diags
    );
}

/// A ternary's branch narrowing ends with the ternary: the next argument
/// of the same call sees the subject as it was before the condition, not
/// as the else branch left it.
#[test]
fn ternary_branch_narrowing_does_not_reach_the_next_argument() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class A { public function a(): int { return 1; } }
class B { public function b(): int { return 1; } }
function take(int $x, int $y): void {}
function run(A|B $x): void {
    take($x instanceof A ? 1 : 2, $x->a());
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::a(")),
        "`$x` is still `A|B` after the ternary, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Same-namespace class wins over a global stub of the same short name
// ═══════════════════════════════════════════════════════════════════════════

/// `new Iterator()` inside `namespace App\Input` must resolve to the
/// project's `App\Input\Iterator`, not the global SPL `\Iterator` stub, so
/// members declared on the project class are recognised.  PHP resolves an
/// unqualified class reference against the current namespace before falling
/// back to the global scope.
#[test]
fn new_same_namespace_class_wins_over_global_stub() {
    let composer_json = r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#;
    let project_iterator = "<?php\nnamespace App\\Input;\nclass Iterator {\n    public function accept(): bool { return true; }\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/Input/Iterator.php", project_iterator)],
        &[("Iterator", ITERATOR_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace App\\Input;\nclass Consumer {\n    public function run(): void {\n        $it = new Iterator();\n        $it->accept();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("accept")),
        "`new Iterator()` must resolve to the same-namespace App\\Input\\Iterator, \
         so `accept()` is a known method, got: {diags:?}"
    );
}

/// PHP never resolves an unqualified class name to a global class: with no
/// `App\Other\Iterator`, `new Iterator()` names a class that does not exist,
/// even though the global SPL `\Iterator` does.  The member access on it
/// reports the missing class, not a missing member.
#[test]
fn new_does_not_fall_back_to_a_global_class_of_the_same_short_name() {
    let composer_json = r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#;

    let (backend, _dir) =
        create_psr4_workspace_with_stubs(composer_json, &[], &[("Iterator", ITERATOR_STUB)]);

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace App\\Other;\nclass Consumer {\n    public function run(): void {\n        $it = new Iterator();\n        $it->accept();\n    }\n}\n";

    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    let on_accept: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("accept"))
        .collect();
    assert_eq!(on_accept.len(), 1, "got: {diags:?}");
    assert_eq!(
        on_accept[0].code,
        Some(Code::String("unknown_class".to_string()))
    );
    assert_eq!(
        message_text(&on_accept[0].message),
        "Cannot check method accept(), because type App\\Other\\Iterator could not be resolved"
    );
}

/// A minimal global `B` stub without the static method the namespaced
/// sibling declares: a diagnostic on `x` proves the static call was wrongly
/// resolved to the global class instead of the same-namespace one.
static GLOBAL_B_STUB: &str = "<?php\nclass B {\n    public static function z(): void {}\n}\n";

/// A static call `B::x()` inside `namespace Src` must resolve `B` to the
/// same-namespace `Src\B`, not a global class `B` that happens to share the
/// short name.  PHP resolves an unqualified class reference against the
/// current namespace first; the global class is only reachable via `\B`.
#[test]
fn static_call_same_namespace_class_wins_over_global_class() {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/"}}}"#;
    let namespaced_b =
        "<?php\nnamespace Src;\nclass B {\n    public static function x(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/B.php", namespaced_b)],
        &[("B", GLOBAL_B_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Src;\nclass A {\n    public static function y(): void {\n        B::x();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::x(")),
        "`B::x()` inside `namespace Src` must resolve to Src\\B where `x()` \
         exists, not the global `B`, got: {diags:?}"
    );
}

/// A class name in code never falls back to the global scope: with no
/// same-namespace class and no import, `B::missing()` inside
/// `namespace Src` names `Src\B`, which does not exist, so no member of
/// the global `B` is checked against it.
#[test]
fn static_call_does_not_fall_back_to_global_class_when_no_same_namespace_class() {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/"}}}"#;

    let (backend, _dir) =
        create_psr4_workspace_with_stubs(composer_json, &[], &[("B", GLOBAL_B_STUB)]);

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Src;\nclass A {\n    public static function y(): void {\n        B::missing();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")),
        "`B::missing()` names `Src\\B`, not the global `B`, got: {diags:?}"
    );
}

/// `use B;` imports the global class, so `B::missing()` inside a namespace
/// resolves to it and is flagged there.
#[test]
fn static_call_resolves_global_class_imported_by_use() {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/"}}}"#;

    let (backend, _dir) =
        create_psr4_workspace_with_stubs(composer_json, &[], &[("B", GLOBAL_B_STUB)]);

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Src;\nuse B;\nclass A {\n    public static function y(): void {\n        B::z();\n        B::missing();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$z")),
        "`B::z()` must resolve to the imported global `B`, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")),
        "`B::missing()` must be flagged on the imported global `B`, got: {diags:?}"
    );
}

static GLOBAL_C_STUB: &str = "<?php\nclass C {\n    public function z(): void {}\n}\n";

/// Run the unknown-member collector over `body` placed in a method of a
/// class in `namespace Src`, with a global `C` (declaring `z()`) and no
/// `Src\C`.
fn diagnostics_in_src_namespace(imports: &str, body: &str) -> Vec<Diagnostic> {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/"}}}"#;
    let (backend, _dir) =
        create_psr4_workspace_with_stubs(composer_json, &[], &[("C", GLOBAL_C_STUB)]);
    let text = format!(
        "<?php\nnamespace Src;\n{imports}\nclass A {{\n    public function y(mixed $x): void {{\n{body}\n    }}\n}}\n"
    );
    unknown_member_diagnostics_with_scope_cache(&backend, "file:///consumer.php", &text)
}

/// Whether a diagnostic flags `missing()` against the global `C`.
fn flags_missing_on_global_c(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| {
        message_text(&d.message).contains("::missing(")
            && !message_text(&d.message).contains("Src\\C")
    })
}

/// `new C()` inside `namespace Src` names `Src\C`, never the global `C`.
#[test]
fn instantiation_does_not_fall_back_to_global_class() {
    let diags = diagnostics_in_src_namespace("", "        $c = new C();\n        $c->missing();");
    assert!(
        !flags_missing_on_global_c(&diags),
        "`new C()` names `Src\\C`, not the global `C`, got: {diags:?}"
    );
}

/// `use C;` imports the global class, so `new C()` is checked against it.
#[test]
fn instantiation_resolves_global_class_imported_by_use() {
    let diags = diagnostics_in_src_namespace(
        "use C;",
        "        $c = new C();\n        $c->z();\n        $c->missing();",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$z")),
        "`new C()` must resolve to the imported global `C`, got: {diags:?}"
    );
    assert!(
        flags_missing_on_global_c(&diags),
        "`missing()` must be flagged on the imported global `C`, got: {diags:?}"
    );
}

/// `new \C()` is an explicit global reference.
#[test]
fn instantiation_with_leading_backslash_reaches_global_class() {
    let diags = diagnostics_in_src_namespace("", "        $c = new \\C();\n        $c->missing();");
    assert!(
        flags_missing_on_global_c(&diags),
        "`new \\C()` must resolve to the global `C`, got: {diags:?}"
    );
}

/// `$x instanceof C` inside `namespace Src` narrows to `Src\C`, never the
/// global `C`.
#[test]
fn instanceof_does_not_fall_back_to_global_class() {
    let diags = diagnostics_in_src_namespace(
        "",
        "        if ($x instanceof C) {\n            $x->missing();\n        }",
    );
    assert!(
        !flags_missing_on_global_c(&diags),
        "`instanceof C` names `Src\\C`, not the global `C`, got: {diags:?}"
    );
}

/// `use C;` imports the global class, so `instanceof C` narrows to it.
#[test]
fn instanceof_resolves_global_class_imported_by_use() {
    let diags = diagnostics_in_src_namespace(
        "use C;",
        "        if ($x instanceof C) {\n            $x->missing();\n        }",
    );
    assert!(
        flags_missing_on_global_c(&diags),
        "`instanceof C` must narrow to the imported global `C`, got: {diags:?}"
    );
}

/// A docblock name follows the same rule as code: `@var C` inside
/// `namespace Src` names `Src\C`, never the global `C`.
#[test]
fn inline_var_does_not_fall_back_to_global_class() {
    let diags =
        diagnostics_in_src_namespace("", "        /** @var C $x */\n        $x->missing();");
    assert!(
        !flags_missing_on_global_c(&diags),
        "`@var C` names `Src\\C`, not the global `C`, got: {diags:?}"
    );
}

/// `use C;` imports the global class, so `@var C` names it.
#[test]
fn inline_var_resolves_global_class_imported_by_use() {
    let diags = diagnostics_in_src_namespace(
        "use C;",
        "        /** @var C $x */\n        $x->z();\n        $x->missing();",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$z")),
        "`@var C` must resolve to the imported global `C`, got: {diags:?}"
    );
    assert!(
        flags_missing_on_global_c(&diags),
        "`missing()` must be flagged on the imported global `C`, got: {diags:?}"
    );
}

/// An explicit `use` import outranks the same-namespace class: with both
/// `Src\B` and `Other\B` in play, `use Other\B;` means `B::imported()`
/// resolves to `Other\B`, and `Src\B`'s own method is unknown there.
#[test]
fn static_call_use_import_wins_over_same_namespace_class() {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/", "Other\\": "other/"}}}"#;
    let namespaced_b =
        "<?php\nnamespace Src;\nclass B {\n    public static function x(): void {}\n}\n";
    let other_b =
        "<?php\nnamespace Other;\nclass B {\n    public static function imported(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/B.php", namespaced_b), ("other/B.php", other_b)],
        &[("B", GLOBAL_B_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Src;\nuse Other\\B;\nclass A {\n    public static function y(): void {\n        B::imported();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("imported")),
        "`use Other\\B` must outrank the same-namespace Src\\B, so \
         `B::imported()` is known, got: {diags:?}"
    );
}

/// A static *property* subject takes a different resolution path than a
/// static call, so it needs its own guard: `B::$inst->localOnly()` inside
/// `namespace Src` must read `$inst` off `Src\B` (typed `Src\Thing`), not
/// off a global `B` whose `$inst` is some unrelated class.
#[test]
fn static_property_subject_same_namespace_class_wins_over_global_class() {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/"}}}"#;
    let namespaced_b = "<?php\nnamespace Src;\nclass B {\n    public static Thing $inst;\n}\n";
    let thing =
        "<?php\nnamespace Src;\nclass Thing {\n    public function localOnly(): void {}\n}\n";
    let global_b = "<?php\nclass B {\n    public static \\GlobalThing $inst;\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/B.php", namespaced_b), ("src/Thing.php", thing)],
        &[
            ("B", global_b),
            ("GlobalThing", "<?php\nclass GlobalThing {}\n"),
        ],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Src;\nclass A {\n    public static function y(): void {\n        B::$inst->localOnly();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("localOnly")),
        "`B::$inst` must read the static property off the same-namespace \
         Src\\B, so `localOnly()` is known, got: {diags:?}"
    );
}

/// A fully-qualified `\B::z()` must reach the global class even when a
/// same-namespace `Src\B` exists: the leading backslash is how PHP escapes
/// the current namespace, so the namespace preference must not apply.
#[test]
fn static_call_leading_backslash_reaches_global_class() {
    let composer_json = r#"{"autoload": {"psr-4": {"Src\\": "src/"}}}"#;
    let namespaced_b =
        "<?php\nnamespace Src;\nclass B {\n    public static function x(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/B.php", namespaced_b)],
        &[("B", GLOBAL_B_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Src;\nclass A {\n    public static function y(): void {\n        \\B::z();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$z")),
        "`\\B::z()` must resolve to the global `B` where `z()` exists, \
         not the same-namespace Src\\B, got: {diags:?}"
    );
}

/// A global `Event` stub without the method the namespaced project class
/// declares: a diagnostic on `siteOnly` proves a relative qualified name was
/// wrongly resolved to the global class.
static GLOBAL_EVENT_STUB: &str =
    "<?php\nclass Event {\n    public function globalOnly(): void {}\n}\n";

/// The project class the relative qualified reference should reach.
static SITE_VIEW_EVENT: &str = "<?php\nnamespace Site\\View;\nclass Event {\n    public function siteOnly(): void {}\n    public static function make(): self { return new self(); }\n}\n";

/// `new View\Event()` inside `namespace Site` must resolve to
/// `Site\View\Event`, not the global `Event`.  PHP resolves a qualified name
/// (a separator but no leading `\`) by prefixing the current namespace, just
/// as it does an unqualified one.
#[test]
fn new_relative_qualified_name_resolves_against_current_namespace() {
    let composer_json = r#"{"autoload": {"psr-4": {"Site\\": "src/"}}}"#;

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/View/Event.php", SITE_VIEW_EVENT)],
        &[("Event", GLOBAL_EVENT_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Site;\nclass Consumer {\n    public function run(): void {\n        $e = new View\\Event();\n        $e->siteOnly();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("siteOnly")),
        "`new View\\Event()` inside `namespace Site` must resolve to \
         Site\\View\\Event where `siteOnly()` exists, got: {diags:?}"
    );
}

/// The same preference applies to a static call on a relative qualified
/// name: `View\Event::make()` inside `namespace Site` is `Site\View\Event`.
#[test]
fn static_call_relative_qualified_name_resolves_against_current_namespace() {
    let composer_json = r#"{"autoload": {"psr-4": {"Site\\": "src/"}}}"#;

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("src/View/Event.php", SITE_VIEW_EVENT)],
        &[("Event", GLOBAL_EVENT_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Site;\nclass Consumer {\n    public function run(): void {\n        View\\Event::make()->siteOnly();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("make")
                || message_text(&d.message).contains("siteOnly")),
        "`View\\Event::make()` inside `namespace Site` must resolve to \
         Site\\View\\Event, got: {diags:?}"
    );
}

/// The current namespace also wins over a *global qualified* class of the
/// same path: with both `Site\View\Event` and a root-namespace
/// `View\Event`, a relative `View\Event` inside `namespace Site` is the
/// former.
#[test]
fn relative_qualified_name_prefers_current_namespace_over_global_path() {
    let composer_json = r#"{"autoload": {"psr-4": {"Site\\": "src/", "": "global/"}}}"#;
    let global_view_event =
        "<?php\nnamespace View;\nclass Event {\n    public function globalViewOnly(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[
            ("src/View/Event.php", SITE_VIEW_EVENT),
            ("global/View/Event.php", global_view_event),
        ],
        &[],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Site;\nclass Consumer {\n    public function run(): void {\n        $e = new View\\Event();\n        $e->siteOnly();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("siteOnly")),
        "`new View\\Event()` must prefer Site\\View\\Event over the global \
         View\\Event, got: {diags:?}"
    );
}

/// An import of the leading segment outranks the current namespace:
/// `use Other\View;` makes `View\Event` mean `Other\View\Event`, even when a
/// `Site\View\Event` also exists.
#[test]
fn relative_qualified_name_import_prefix_wins_over_current_namespace() {
    let composer_json = r#"{"autoload": {"psr-4": {"Site\\": "src/", "Other\\": "other/"}}}"#;
    let other_event = "<?php\nnamespace Other\\View;\nclass Event {\n    public function importedOnly(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[
            ("src/View/Event.php", SITE_VIEW_EVENT),
            ("other/View/Event.php", other_event),
        ],
        &[("Event", GLOBAL_EVENT_STUB)],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Site;\nuse Other\\View;\nclass Consumer {\n    public function run(): void {\n        $e = new View\\Event();\n        $e->importedOnly();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("importedOnly")),
        "`use Other\\View` must expand `View\\Event` to Other\\View\\Event \
         rather than Site\\View\\Event, got: {diags:?}"
    );
}

/// A leading backslash still escapes to the global scope: `\View\Event`
/// means the global `View\Event`, never `Site\View\Event`.
#[test]
fn leading_backslash_qualified_name_reaches_global_namespace() {
    let composer_json = r#"{"autoload": {"psr-4": {"Site\\": "src/", "": "global/"}}}"#;
    let global_view_event =
        "<?php\nnamespace View;\nclass Event {\n    public function globalViewOnly(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[
            ("src/View/Event.php", SITE_VIEW_EVENT),
            ("global/View/Event.php", global_view_event),
        ],
        &[],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Site;\nclass Consumer {\n    public function run(): void {\n        $e = new \\View\\Event();\n        $e->globalViewOnly();\n        $e->siteOnly();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("globalViewOnly")),
        "`new \\View\\Event()` must resolve to the global View\\Event, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("siteOnly")),
        "`\\View\\Event` must not pick up Site\\View\\Event's members, got: {diags:?}"
    );
}

/// A relative qualified name never falls back to the global namespace:
/// with no `Site\View\Event`, `new View\Event()` inside `namespace Site`
/// still names that class, not the global `View\Event`, so none of the
/// latter's members are checked against it.
#[test]
fn relative_qualified_name_does_not_fall_back_to_global_namespace() {
    let composer_json = r#"{"autoload": {"psr-4": {"Site\\": "src/", "": "global/"}}}"#;
    let global_view_event =
        "<?php\nnamespace View;\nclass Event {\n    public function globalViewOnly(): void {}\n}\n";

    let (backend, _dir) = create_psr4_workspace_with_stubs(
        composer_json,
        &[("global/View/Event.php", global_view_event)],
        &[],
    );

    let uri = "file:///consumer.php";
    let text = "<?php\nnamespace Site;\nclass Consumer {\n    public function run(): void {\n        $e = new View\\Event();\n        $e->missingMethod();\n    }\n}\n";

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .filter(|d| message_text(&d.message).contains("missingMethod"))
            .all(|d| message_text(&d.message).contains("Site\\View\\Event")),
        "`new View\\Event()` names `Site\\View\\Event`, not the global \
         `View\\Event`, got: {diags:?}"
    );
}

// ─── Array callables are data, not member accesses ──────────────────────────

/// A `[Class::class, 'method']` pair nested in a returned array is plain
/// data (a `list<list<string>>`), not a callable, so its second element
/// must not be validated as a static method.
#[test]
fn array_of_class_string_pairs_is_not_validated_as_callables() {
    let backend = create_test_backend();
    let uri = "file:///pairs.php";
    let text = concat!(
        "<?php\n",
        "class Chart {}\n",
        "class Report {}\n",
        "class Registry {\n",
        "    public function names(): array {\n",
        "        return [\n",
        "            [Chart::class, 'svg'],\n",
        "            [Report::class, 'xml'],\n",
        "        ];\n",
        "    }\n",
        "}\n",
    );

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "data pairs like [Chart::class, 'svg'] must not be validated as method calls, got: {diags:?}"
    );
}

/// A `[$var, 'method']` pair passed as the data argument of `array_filter`
/// (whose first parameter is the array, not the callback) must not be
/// validated as an instance method call on the variable.
#[test]
fn array_data_argument_to_builtin_is_not_validated_as_callable() {
    let backend = create_test_backend();
    let uri = "file:///data_arg.php";
    let text = concat!(
        "<?php\n",
        "function build(string $prefix): array {\n",
        "    return array_filter([$prefix, 'match']);\n",
        "}\n",
    );

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a data array passed to array_filter must not be validated as a method call, got: {diags:?}"
    );
}

// ─── Mockery verification chains resolve through the real return type ──────

/// `Mockery\LegacyMockInterface::shouldHaveReceived()` is declared
/// `@return self`, but the concrete mock always builds a
/// `Mockery\VerificationDirector`. Honouring the declared `self` sends
/// the chained `->with()` call back to the mock interface (which has no
/// `with()`), producing a false-positive unknown-member diagnostic.
#[test]
fn mockery_should_have_received_chain_resolves_to_verification_director() {
    let backend = create_test_backend();
    let uri = "file:///mockery_verification.php";
    let text = r#"<?php
namespace Mockery {
    interface LegacyMockInterface {
        /** @return self */
        public function shouldHaveReceived($method, $args = null);
    }
    interface MockInterface extends LegacyMockInterface {}
    class VerificationDirector {
        public function with(...$args): self { return $this; }
        public function once(): self { return $this; }
    }
}
namespace App {
    class ProductCacheService {}

    class TestBase {
        /**
         * @param string $abstract
         * @return \Mockery\MockInterface
         */
        protected function mock($abstract) {}
    }

    class ExampleTest extends TestBase {
        public function test(): void {
            $service = $this->mock(ProductCacheService::class);
            $service->shouldHaveReceived('store')->with([10, 20], [])->once();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("with")),
        "shouldHaveReceived()->with(...) must resolve through VerificationDirector, got: {diags:?}"
    );
}

#[test]
fn this_in_anonymous_class_resolves_to_anon_not_outer() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Test
{
    public function make(): object
    {
        return new class (5) {
            public function __construct(private readonly int $value) {}

            public function get(): int
            {
                return $this->value;
            }
        };
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("value")),
        "$this->value inside the anonymous class must resolve to the anon class, got: {diags:?}"
    );
}

#[test]
fn this_method_call_in_anonymous_class_resolves_to_anon() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    // `$this->helper()` inside the anonymous class must resolve against
    // the anonymous class, and a member missing on the anonymous class
    // (but present on the outer class) must still be flagged.
    let text = r#"<?php
class Outer
{
    public function outerOnly(): void {}

    public function make(): object
    {
        return new class {
            public function helper(): int { return 1; }

            public function run(): void
            {
                $this->helper();
                $this->outerOnly();
            }
        };
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("helper")),
        "$this->helper() must resolve on the anonymous class, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("outerOnly")),
        "$this->outerOnly() (defined only on Outer) must be flagged inside the anon class, got: {diags:?}"
    );
}

#[test]
fn this_after_anonymous_class_still_resolves_to_outer() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    // After the anonymous class body, `$this` must return to the outer
    // class so its own members still resolve.
    let text = r#"<?php
class Outer
{
    public function outerProp(): void {}

    public function make(): void
    {
        $x = new class {
            public function inner(): void {}
        };
        $this->outerProp();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("outerProp")),
        "$this->outerProp() after the anon class must resolve on Outer, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// property_exists() / method_exists() narrowing
// ═══════════════════════════════════════════════════════════════════════════

/// Inside `if (property_exists($x, 'Name'))`, accessing `$x->Name` must
/// not be flagged — the guard proves the (dynamically populated) property
/// exists.  PHPStan models this as `object&hasProperty(Name)`.
#[test]
fn property_exists_guard_allows_property_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (property_exists($response, 'MerchantErrorMessage')) {
        if ($response->MerchantErrorMessage && is_string($response->MerchantErrorMessage)) {
            throw new \RuntimeException($response->MerchantErrorMessage);
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "property_exists guard must allow the guarded property, got: {diags:?}"
    );
}

/// A `&&` chain of two property_exists guards proves both properties.
#[test]
fn property_exists_and_chain_allows_both_properties() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (property_exists($response, 'CardHolderErrorMessage') && property_exists($response, 'CardHolderMessageMustBeShown')) {
        if ($response->CardHolderMessageMustBeShown && is_string($response->CardHolderErrorMessage)) {
            throw new \RuntimeException($response->CardHolderErrorMessage);
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("CardHolder")),
        "chained property_exists guards must allow both properties, got: {diags:?}"
    );
}

/// Without the guard the unknown property is still flagged — the
/// narrowing must not leak outside the guarded branch.
#[test]
fn property_access_outside_property_exists_guard_still_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (property_exists($response, 'MerchantErrorMessage')) {
        echo 'ok';
    }
    echo $response->MerchantErrorMessage;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "access after the guarded branch must still be flagged, got: {diags:?}"
    );
}

/// A property other than the guarded one is still flagged inside the
/// branch.
#[test]
fn property_exists_guard_only_proves_the_guarded_name() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (property_exists($response, 'MerchantErrorMessage')) {
        echo $response->SomethingElse;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("SomethingElse")),
        "unguarded property inside the branch must still be flagged, got: {diags:?}"
    );
}

/// The else branch of a positive guard proves nothing — the member is
/// absent there, so access is still flagged.
#[test]
fn property_exists_else_branch_still_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (property_exists($response, 'MerchantErrorMessage')) {
        echo 'ok';
    } else {
        echo $response->MerchantErrorMessage;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "else branch of property_exists must still flag the property, got: {diags:?}"
    );
}

/// After a guard clause `if (!property_exists($x, 'p')) { return; }`,
/// the property is known to exist.
#[test]
fn negated_property_exists_guard_clause_allows_access_after() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response): void {
    if (!property_exists($response, 'MerchantErrorMessage')) {
        return;
    }
    echo $response->MerchantErrorMessage;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "negated property_exists guard clause must allow access after it, got: {diags:?}"
    );
}

/// `method_exists($x, 'name')` proves the method inside the branch.
#[test]
fn method_exists_guard_allows_method_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Handler {
    public function run(): void {}
}
function check(Handler $handler): void {
    if (method_exists($handler, 'customHook')) {
        $handler->customHook();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("customHook")),
        "method_exists guard must allow the guarded method, got: {diags:?}"
    );
}

/// A dynamic (non-literal) member name proves the existence of *some*
/// member but not which one — nothing is added, and other accesses stay
/// flagged.
#[test]
fn property_exists_with_dynamic_name_adds_nothing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public int $code = 0;
}
function check(Response $response, string $name): void {
    if (property_exists($response, $name)) {
        echo $response->MerchantErrorMessage;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "dynamic property_exists must not prove arbitrary properties, got: {diags:?}"
    );
}

/// PHPUnit's `assertTrue()` carries `@phpstan-assert true $condition`, so
/// `assertTrue(property_exists($x, 'p'))` re-exports the inner condition
/// exactly like `if (property_exists($x, 'p'))`: the guarded property must
/// not be flagged afterwards.
#[test]
fn assert_true_property_exists_reexports_the_guard() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class TestCase {
    /** @phpstan-assert true $condition */
    public static function assertTrue(mixed $condition): void {}
}
class Response {
    public int $code = 0;
}
class ResponseTest extends TestCase {
    public function check(Response $response): void {
        self::assertTrue(property_exists($response, 'MerchantErrorMessage'));
        echo $response->MerchantErrorMessage;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "assertTrue(property_exists(...)) must prove the property, got: {diags:?}"
    );
}

/// The `@psalm-assert` spelling of the re-export tag is handled the same
/// as `@phpstan-assert`.
#[test]
fn assert_true_property_exists_reexports_the_guard_psalm_notation() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class TestCase {
    /** @psalm-assert true $condition */
    public static function assertTrue(mixed $condition): void {}
}
class Response {
    public int $code = 0;
}
class ResponseTest extends TestCase {
    public function check(Response $response): void {
        self::assertTrue(property_exists($response, 'MerchantErrorMessage'));
        echo $response->MerchantErrorMessage;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("MerchantErrorMessage")),
        "@psalm-assert true must re-export like @phpstan-assert, got: {diags:?}"
    );
}

/// The re-exported proof is scoped to the assertion: without it, the
/// unknown property is still flagged.  This guards against the narrowing
/// leaking to every property on the class.
#[test]
fn assert_true_property_exists_only_proves_the_guarded_name() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class TestCase {
    /** @phpstan-assert true $condition */
    public static function assertTrue(mixed $condition): void {}
}
class Response {
    public int $code = 0;
}
class ResponseTest extends TestCase {
    public function check(Response $response): void {
        self::assertTrue(property_exists($response, 'MerchantErrorMessage'));
        echo $response->CardHolderErrorMessage;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("CardHolderErrorMessage")),
        "only the guarded property is proven, got: {diags:?}"
    );
}

/// The full backoffice pattern: `viewData()` returns `mixed`,
/// `assertIsObject()` (a `@psalm-assert object` guard) narrows it to
/// `object`, and `assertTrue(property_exists(...))` re-exports the
/// property proof.  Member access on the result must not be flagged as an
/// unresolved type.
#[test]
fn assert_is_object_then_assert_true_property_exists() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class TestCase {
    /** @phpstan-assert object $actual */
    public static function assertIsObject(mixed $actual): void {}
    /** @phpstan-assert true $condition */
    public static function assertTrue(mixed $condition): void {}
}
class ControllerTest extends TestCase {
    public function testEdit(): void {
        $model = $this->viewData();
        self::assertIsObject($model);
        self::assertTrue(property_exists($model, 'value'));
        echo $model->value;
    }
    public function viewData(): mixed { return null; }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("$model")),
        "assertIsObject + assertTrue(property_exists) must resolve the subject, got: {diags:?}"
    );
}

/// `isset($obj->prop)` in an `if` proves the property exists inside the
/// branch, exactly like `property_exists($obj, 'prop')`.
#[test]
fn isset_property_guard_allows_property_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class CanApply {
    public int $id = 0;
}
function probeIsset(CanApply $item): int {
    if (isset($item->salesCampaignGroupId)) {
        return $item->salesCampaignGroupId;
    }
    return 0;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("salesCampaignGroupId")),
        "isset($item->prop) guard must allow the guarded property, got: {diags:?}"
    );
}

/// The property guarded by `isset` must still be flagged outside the
/// branch — the proof does not leak past the `if`.
#[test]
fn property_access_outside_isset_guard_still_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class CanApply {
    public int $id = 0;
}
function probeIsset(CanApply $item): int {
    if (isset($item->salesCampaignGroupId)) {
        echo 'ok';
    }
    return $item->salesCampaignGroupId;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("salesCampaignGroupId")),
        "access after the isset branch must still be flagged, got: {diags:?}"
    );
}

/// The left side of `??` and `??=` fetches its properties the way `isset()`
/// does, so a missing one is no error, but a missing method on that side is
/// still called and still fails.
#[test]
fn null_coalescing_fetches_like_isset_but_calls_methods() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Holder {
    public ?Holder $next = null;
    public function run(): string {
        $this->cache ??= [];
        echo $this->next->label['x'] ?? '';
        echo static::$shared ?? '';
        return $this->missing()->label ?? '';
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().any(|m| m.contains("missing()")),
        "{messages:?}"
    );
    for fetched in ["cache", "label", "shared"] {
        assert!(
            !messages.iter().any(|m| m.contains(fetched)),
            "{fetched}: {messages:?}"
        );
    }
}

/// `!empty($obj->prop)` implies `isset($obj->prop)`, so it proves the
/// property on every union member, as does the guard clause
/// `if (empty($obj->prop)) return;`.  A bare `empty()` proves nothing.
#[test]
fn not_empty_property_guard_allows_property_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class ApiError {
    public function message(): string { return ''; }
}
/** @return object|array|ApiError */
function fetchInfo() { return new stdClass(); }
function probeNotEmpty(): void {
    $result = fetchInfo();
    if (!empty($result->name)) {
        echo $result->name;
    }
    if (empty($result->slug)) {
        return;
    }
    echo $result->slug;
}
function probeEmpty(): void {
    $result = fetchInfo();
    if (empty($result->version)) {
        echo $result->version;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags.iter().any(|d| {
            let msg = message_text(&d.message);
            msg.contains("::name(") || msg.contains("::slug(")
        }),
        "!empty($result->prop) must allow the guarded property, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$version")),
        "a bare empty() must not prove the property, got: {diags:?}"
    );
}

/// `isset($obj->prop)` in a ternary condition proves the property inside
/// the then-branch.
#[test]
fn isset_property_ternary_allows_property_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class CanApply {
    public int $id = 0;
}
function probeTernary(CanApply $item): mixed {
    return isset($item->qty) ? $item->qty : 1;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("qty")),
        "isset($item->qty) ternary must allow the guarded property, got: {diags:?}"
    );
}

/// `property_exists($obj, 'prop')` in a ternary condition proves the
/// property inside the then-branch, exactly like the `if` form.
#[test]
fn property_exists_ternary_allows_property_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class CanApply {
    public int $id = 0;
}
function probeTernary(CanApply $item): mixed {
    return property_exists($item, 'qty') ? $item->qty : 1;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("qty")),
        "property_exists ternary must allow the guarded property, got: {diags:?}"
    );
}

/// The else-branch of a `property_exists` ternary proves nothing — the
/// guarded property is still flagged there.
#[test]
fn property_exists_ternary_else_branch_still_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class CanApply {
    public int $id = 0;
}
function probeTernary(CanApply $item): mixed {
    return property_exists($item, 'qty') ? 1 : $item->qty;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("qty")),
        "else-branch of a property_exists ternary must still flag the property, got: {diags:?}"
    );
}

/// `assertFalse()` carries `@phpstan-assert false $condition`, so
/// `assertFalse(is_string($x))` re-exports the inverse of the guard —
/// after it, a `string|Foo` union is narrowed to `Foo`.
#[test]
fn assert_false_reexports_the_inverse_guard() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class TestCase {
    /** @phpstan-assert false $condition */
    public static function assertFalse(mixed $condition): void {}
}
class Widget {
    public function render(): string { return ''; }
}
class WidgetTest extends TestCase {
    public function check(string|Widget $value): void {
        self::assertFalse(is_string($value));
        echo $value->render();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("render")),
        "assertFalse(is_string($value)) must narrow away the string branch, got: {diags:?}"
    );
}

/// PHPUnit's `assertIs*` / `assertIsNot*` family (`@phpstan-assert <scalar>`)
/// narrows a `string|Widget` union like the matching `is_*()` guard: a
/// positive object/array assertion keeps or drops the class member, and the
/// `assertIsNot*` negations drop or keep it symmetrically.  The scalar
/// pseudo-types name no class, so they must route through the type-guard
/// machinery rather than being treated as class narrowings.
#[test]
fn phpunit_scalar_type_asserts_narrow_a_union() {
    let stubs = r#"
class TestCase {
    /** @phpstan-assert object $actual */
    public static function assertIsObject(mixed $actual): void {}
    /** @phpstan-assert !object $actual */
    public static function assertIsNotObject(mixed $actual): void {}
    /** @phpstan-assert string $actual */
    public static function assertIsString(mixed $actual): void {}
    /** @phpstan-assert !string $actual */
    public static function assertIsNotString(mixed $actual): void {}
    /** @phpstan-assert array<mixed> $actual */
    public static function assertIsArray(mixed $actual): void {}
}
class Widget { public function render(): string { return ''; } }
"#;
    // (assertion body, whether `render()` should be flagged as invalid).
    // When Widget is dropped, `$x` narrows to `string`, so `render()` is a
    // scalar-member-access error rather than an unknown member — hence the
    // test inspects all slow diagnostics, not only `unknown_member`.
    let cases: [(&str, bool); 5] = [
        // Keeps Widget → render valid.
        ("self::assertIsObject($x);", false),
        ("self::assertIsNotString($x);", false),
        // Drops Widget → render on the surviving `string`, flagged.
        ("self::assertIsNotObject($x);", true),
        ("self::assertIsString($x);", true),
        ("self::assertIsArray($x);", true),
    ];
    for (body, should_flag) in cases {
        let backend = create_test_backend();
        {
            let mut cfg = backend.config();
            cfg.diagnostics.unresolved_member_access = Some(true);
            backend.set_config(cfg);
        }
        let uri = "file:///test.php";
        let text = format!(
            "<?php\n{stubs}\nclass T extends TestCase {{ public function check(string|Widget $x): void {{ {body} $x->render(); }} }}\n"
        );
        backend.update_ast(uri, &text);
        let mut diags = Vec::new();
        backend.collect_slow_diagnostics(uri, &text, &mut diags);
        let flagged = diags
            .iter()
            .any(|d| message_text(&d.message).contains("render"));
        assert_eq!(
            flagged, should_flag,
            "case `{body}` expected render flagged={should_flag}, got {flagged}: {diags:?}"
        );
    }
}

/// Indexing a call result inline (`call(...)[0]->member`) must resolve
/// the element type of the return so member access on it is checked.
///
/// A method declared `@return T[]` with a `class-string<T>` argument
/// binds `T` from the call-site argument, so
/// `$a->findChildrenOfType(Attr::class)[0]` is an `Attr`: a real method
/// on `Attr` must not be flagged, but an unknown one must be.
#[test]
fn inline_indexed_template_call_resolves_element_member() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Node {
    public function getParent(): ?Node { return null; }
}
class Attr extends Node {
    public function attrName(): string { return ''; }
}
class Holder {
    /**
     * @template T of Node
     * @param class-string<T> $type
     * @return T[]
     */
    public function findChildrenOfType(string $type): array { return []; }
}
function run(Holder $a): void {
    $a->findChildrenOfType(Attr::class)[0]->attrName();
    $a->findChildrenOfType(Attr::class)[0]->bogusMethod();
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("attrName")),
        "real method on the inferred element type must not be flagged, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("bogusMethod")),
        "unknown method on the inferred element type must be flagged, got: {diags:?}"
    );
}

/// `EnumName::cases()[0]->member` must resolve to the enum instance so
/// member access is checked, because `cases()` returns a list of the
/// enum's own instances even though the stub declares it `: array`.
#[test]
fn inline_indexed_enum_cases_resolves_element_member() {
    let backend = create_test_backend_with_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Priority: int
{
    case Low = 1;
    case High = 3;
}
function run(): void {
    echo Priority::cases()[0]->value;
    echo Priority::cases()[0]->bogusProp;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::value(")),
        "backed-enum 'value' property must not be flagged, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("bogusProp")),
        "unknown property on the enum instance must be flagged, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// $this / self / static suppression inside traits
// ═══════════════════════════════════════════════════════════════════════════

/// `$this->` inside a trait method must resolve against the host class
/// that uses the trait, not the trait itself.
#[test]
fn no_diagnostic_for_this_member_access_inside_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait LogsErrors {
    public function logError(): void {
        $this->model;
        $this->eventType;
    }
}

class ImportJob {
    use LogsErrors;
    public string $model = 'Product';
    public string $eventType = 'import';
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this-> inside trait, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_this_method_call_inside_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait Cacheable {
    public function cache(): void {
        $this->getCacheKey();
    }
}

class Product {
    use Cacheable;
    public function getCacheKey(): string { return ''; }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this->method() inside trait, got: {:?}",
        diags
    );
}

/// `self::`/`static::` inside a trait can reference members declared on
/// the host class.
#[test]
fn no_diagnostic_for_self_static_inside_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait HasDefaults {
    public static function create(): void {
        self::DEFAULT_NAME;
        static::factory();
    }
}

class User {
    use HasDefaults;
    const DEFAULT_NAME = 'admin';
    public static function factory(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for self::/static:: inside trait, got: {:?}",
        diags
    );
}

/// Only `$this`/`self`/`static`/`parent` are suppressed inside traits; a
/// typed variable must still be diagnosed normally.
#[test]
fn variable_inside_trait_still_diagnosed() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}
}

trait MyTrait {
    public function doStuff(Foo $x): void {
        $x->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("Foo")),
        "expected diagnostic for unknown method on typed variable inside trait, got: {:?}",
        diags
    );
}

/// A parameter typed `self` inside a trait is an instance of a class using
/// the trait, so it sees the `@phpstan-require-extends` class's members the
/// way `$this` does, in a method and in a closure (Laravel model events).
#[test]
fn self_typed_parameter_inside_trait_sees_required_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
abstract class Model {
    public function getTable(): string { return ''; }
    public static function saving(\Closure $callback): void {}
}

/** @phpstan-require-extends Model */
trait Stamps {
    public static function bootStamps(): void {
        static::saving(static function (self $model): void {
            $model->getTable();
            $model->notOnModel();
        });
    }

    public static function viaParameter(self $model): string {
        return $model->getTable();
    }
}

class Post extends Model {
    use Stamps;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<String> = diags
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(
        !messages.iter().any(|m| m.contains("getTable")),
        "getTable() comes from the required class, got: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("notOnModel")),
        "a member neither the trait nor the required class has must still be flagged, got: {messages:?}"
    );
}

/// Narrowing by an interface that requires the subject's class keeps the
/// interface: its members resolve, and so do the required class's members
/// on a subject that was only `object` before the check.
#[test]
fn instanceof_interface_requiring_the_subject_class_keeps_its_members() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
abstract class Base { public function id(): int { return 1; } }

/** @phpstan-require-extends Base */
interface Tagged { public function tag(): string; }

function narrowed(Base $b, object $o): void {
    if ($b instanceof Tagged) {
        $b->tag();
        $b->id();
        $b->missingOnB();
    }
    if (!$b instanceof Tagged) {
        throw new \Exception();
    }
    $b->tag();
    if ($o instanceof Tagged) {
        $o->tag();
        $o->id();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<String> = diags
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(
        !messages
            .iter()
            .any(|m| m.contains("tag") || m.contains("id()")),
        "the interface's and the required class's members resolve, got: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("missingOnB")),
        "a member neither type has is still flagged, got: {messages:?}"
    );
}

/// `self` written anywhere in a trait, not only on a parameter, names a
/// class using the trait, so a return type, a property type, a `@var` tag
/// and a `self|Foo` parameter all see the required class's members.
#[test]
fn self_inside_trait_sees_required_class_everywhere() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
abstract class Model {
    public function getTable(): string { return ''; }
}

class Other {}

function make(): mixed { return null; }

/** @phpstan-require-extends Model */
trait Stamps {
    public ?self $parent = null;

    public function fluent(): self { return $this; }

    public function run(self $model, self|Other $either): void {
        $model->fluent()->getTable();
        $model->parent?->getTable();
        $this->fluent()->getTable();
        $this->parent?->getTable();
        if ($either instanceof Other) {
            return;
        }
        $either->getTable();

        /** @var self $m */
        $m = make();
        $m->getTable();
        $m->notOnModel();
    }
}

class Post extends Model {
    use Stamps;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<String> = diags
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(
        !messages.iter().any(|m| m.contains("getTable")),
        "getTable() comes from the required class, got: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("notOnModel")),
        "a member neither the trait nor the required class has must still be flagged, got: {messages:?}"
    );
}

/// `$this->` and `static::` inside a closure nested within a trait
/// method should be suppressed just like direct trait method bodies.
#[test]
fn no_diagnostic_for_this_inside_closure_in_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait SalesInfoGlobalTrait {
    public function getSalesInfo(): void {
        $items = array_map(function ($item) {
            $this->model;
            $this->eventType;
            static::where();
            static::query();
        }, []);
    }
}

class SalesReport {
    use SalesInfoGlobalTrait;
    public string $model = 'Sale';
    public string $eventType = 'report';
    public static function where(): void {}
    public static function query(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this/static:: inside closure in trait, got: {:?}",
        diags
    );
}

/// `$this->` inside an arrow function nested within a trait method.
#[test]
fn no_diagnostic_for_this_inside_arrow_fn_in_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait FilterTrait {
    public function applyFilter(): void {
        $fn = fn() => $this->filterColumn;
    }
}

class Report {
    use FilterTrait;
    public string $filterColumn = 'status';
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this-> inside arrow fn in trait, got: {:?}",
        diags
    );
}

/// `static::where(...)->update(...)` inside a trait method: the subject
/// text for `update` is a chain rooted at `static`, so the suppression
/// must recognise the root keyword rather than require an exact match.
#[test]
fn no_diagnostic_for_chain_rooted_at_static_inside_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait SalesInfoGlobalTrait {
    public function updateSalesInfo(): void {
        static::where('column', 'value')->update(['sales' => 1]);
    }
}

class SalesReport extends \Illuminate\Database\Eloquent\Model {
    use SalesInfoGlobalTrait;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for static::...->method() chain inside trait, got: {:?}",
        diags
    );
}

/// `$this->relation()->first()` inside a trait method: the subject text
/// for `first` is a chain rooted at `$this`.
#[test]
fn no_diagnostic_for_chain_rooted_at_this_inside_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait HasRelation {
    public function loadRelation(): void {
        $this->items()->first();
    }
}

class Order {
    use HasRelation;
    /** @return \Illuminate\Database\Eloquent\Builder */
    public function items(): object { return new \stdClass(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this->...->method() chain inside trait, got: {:?}",
        diags
    );
}

/// `static::where(...)` inside a closure within a trait method.
#[test]
fn no_diagnostic_for_chain_rooted_at_static_inside_closure_in_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait SalesInfoGlobalTrait {
    public function updateSalesInfo(): void {
        $items = array_map(function ($item) {
            static::where('col', 'val')->update(['x' => 1]);
        }, []);
    }
}

class SalesReport extends \Illuminate\Database\Eloquent\Model {
    use SalesInfoGlobalTrait;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for static:: chain inside closure in trait, got: {:?}",
        diags
    );
}

/// `self::create(...)` chain inside a trait.
#[test]
fn no_diagnostic_for_self_chain_inside_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait Creatable {
    public function duplicate(): void {
        self::create(['name' => 'copy'])->save();
    }
}

class Product extends \Illuminate\Database\Eloquent\Model {
    use Creatable;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for self::...->method() chain inside trait, got: {:?}",
        diags
    );
}

/// A chain from `$this` inside a trait whose subject resolves to a class
/// (here through a property the trait's user declares) is checked like
/// the same chain through a variable.
#[test]
fn chain_rooted_at_this_inside_trait_is_checked_once_resolved() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Manager {
    public function known(): void {}
}
trait SwitchesWorkspace {
    protected function switchTo(int $id): void {
        $this->manager->known();
        $this->manager->missing();
        $m = $this->manager;
        $m->alsoMissing();
    }
}
class FirstTest {
    use SwitchesWorkspace;
    protected Manager $manager;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("Manager::missing()") && m.contains("not found")),
        "expected the chain from $this to be checked, got: {messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("Manager::alsoMissing()")),
        "expected the variable to be checked, got: {messages:?}"
    );
    assert!(
        !messages.iter().any(|m| m.contains("known")),
        "a member Manager declares must not be flagged, got: {messages:?}"
    );
}

/// A fluent chain inside a trait that comes back to the trait itself
/// only knows the trait's own members, not the host's, so it stays
/// unchecked like a bare `$this`.
#[test]
fn no_diagnostic_for_fluent_chain_back_to_trait() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait Fluent {
    /** @return $this */
    public function with(): static { return $this; }
    public function run(): void {
        $this->with()->hostMethod();
        static::make()->hostMethod();
    }
    public static function make(): static { return new static(); }
}
class Host {
    use Fluent;
    public function hostMethod(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for a chain back to the trait, got: {diags:?}"
    );
}

/// Non-self-referencing subjects inside a trait must still be diagnosed;
/// the `$this`/`self`/`static`/`parent` suppression must not swallow them.
#[test]
fn variable_chain_inside_trait_still_diagnosed() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Widget {
    public function knownMethod(): void {}
}
trait BadTrait {
    public function doStuff(Widget $w): void {
        $w->nonExistentMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonExistentMethod")
                && message_text(&d.message).contains("not found")),
        "expected diagnostic for non-self-referencing subject inside trait, got: {:?}",
        diags
    );
}

/// A trait's own member accessed via a variable holding an anonymous
/// class instance that uses the trait.
#[test]
fn no_diagnostic_for_trait_method_on_anonymous_class_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
trait Greetable {
    public function greet(): string { return "hello"; }
}

function test(): void {
    $obj = new class {
        use Greetable;
    };
    $obj->greet();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for trait member on anonymous class variable, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// $this / self / parent edge cases
// ═══════════════════════════════════════════════════════════════════════════

/// `$this->` in one class must not be confused with `$this` in an
/// unrelated class earlier in the same file.
#[test]
fn no_diagnostic_for_this_in_second_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class First {
    public function a(): void {}
}
class Second {
    public function b(): void {
        $this->b();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for $this->b() in Second, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_method_on_this_in_second_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class First {
    public function a(): void {}
}
class Second {
    public function b(): void {
        $this->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")
                && message_text(&d.message).contains("not found")),
        "expected diagnostic for $this->nonexistent() scoped to Second, got: {:?}",
        diags
    );
}

/// `parent::` inside an anonymous class body resolves against the
/// anonymous class's own `extends` target.
#[test]
fn no_diagnostic_for_parent_in_anonymous_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public function baseMethod(): void {}
}
class Outer {
    public function make(): void {
        $anon = new class extends Base {
            public function test(): void {
                parent::baseMethod();
            }
        };
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for parent::baseMethod() inside anonymous class, got: {:?}",
        diags
    );
}

/// A variable holding an anonymous class instance (assigned outside the
/// anonymous class body) must resolve members via the anonymous class's
/// `ClassInfo`, inheriting from its parent.
#[test]
fn no_diagnostic_for_method_on_anonymous_class_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    public function hello(): string { return "hi"; }
}

function test(): void {
    $model = new class extends Base {};
    $model->hello();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for method on anonymous class variable, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_method_on_anonymous_class_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(): void {
    $obj = new class {
        public function known(): void {}
    };
    $obj->unknown();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("unknown")
                && message_text(&d.message).contains("not found")),
        "expected unknown member diagnostic on anonymous class variable, got: {:?}",
        diags
    );
}

/// A `self::CONST` reference inside a class-level attribute sits before
/// the `class` keyword and the body braces, so the enclosing class must
/// be found via its declaration span (which includes the leading
/// attribute) rather than the body span.
#[test]
fn no_diagnostic_for_self_const_in_class_level_attribute() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
#[Route(name: self::ROUTE)]
class HealthCheckController
{
    public const string ROUTE = 'health-check';
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("ROUTE")
                || message_text(&d.message).contains("could not be resolved")),
        "expected no self::ROUTE diagnostic, got: {:?}",
        diags
    );
}

/// A standalone multi-variable `@var` block inside a closure body
/// (without a following assignment) should declare types for untyped
/// closure parameters.
#[test]
fn no_diagnostic_for_standalone_var_docblock_in_closure() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class App {
    public function make(string $class): mixed { return new $class; }
}

class Foo {
    public function test(): void {
        $fn = function ($app, $params) {
            /**
             * @var App                      $app
             * @var array{indexName: string} $params
             */
            $app->make('Something');
        };
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics when @var declares closure param type, got: {:?}",
        diags
    );
}

/// The flip side: when `@var` resolves the type, unknown members should
/// still be flagged (proves the type was actually resolved).
#[test]
fn flags_unknown_member_with_standalone_var_docblock_in_closure() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class App {
    public function make(string $class): mixed { return new $class; }
}

class Foo {
    public function test(): void {
        $fn = function ($app) {
            /** @var App $app */
            $app->nonExistentMethod();
        };
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonExistentMethod")),
        "expected unknown member diagnostic for nonExistentMethod, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Object shapes (@return object{...})
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_object_shape_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Factory {
    /**
     * @return object{name: string, age: int}
     */
    public function create(): object {
        return (object)['name' => 'test', 'age' => 1];
    }
}

class Consumer {
    public function test(): void {
        $factory = new Factory();
        $obj = $factory->create();
        echo $obj->name;
        echo $obj->age;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for object shape property, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_property_on_object_shape() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Factory {
    /**
     * @return object{name: string, age: int}
     */
    public function create(): object {
        return (object)['name' => 'test', 'age' => 1];
    }
}

class Consumer {
    public function test(): void {
        $obj = (new Factory())->create();
        echo $obj->missing;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.iter().any(|d| message_text(&d.message)
            == "Property object{name: string, age: int}::$missing not found"),
        "expected diagnostic for missing property on object shape, got: {:?}",
        diags
    );
}

#[test]
fn unknown_property_on_object_shape_parameter_names_the_shape() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/** @param object{id: string, email?: string|null} $u */
function f(object $u): void {
    echo $u->emial;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec!["Property object{id: string, email?: string|null}::$emial not found"],
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Union type member resolution
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_member_on_any_union_branch() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Cat {
    public function purr(): void {}
    public function eat(): void {}
}
class Dog {
    public function bark(): void {}
    public function eat(): void {}
}
class Shelter {
    /**
     * @return Cat|Dog
     */
    public function adopt(): Cat|Dog {
        return new Cat();
    }
}

class Test {
    public function run(): void {
        $shelter = new Shelter();
        $pet = $shelter->adopt();
        $pet->eat();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected when the member exists on every union branch, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_missing_from_all_union_branches() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Cat {
    public function purr(): void {}
}
class Dog {
    public function bark(): void {}
}
class Shelter {
    /**
     * @return Cat|Dog
     */
    public function adopt(): Cat|Dog {
        return new Cat();
    }
}

class Test {
    public function run(): void {
        $shelter = new Shelter();
        $pet = $shelter->adopt();
        $pet->fly();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("fly")),
        "expected diagnostic for member missing from all union branches, got: {:?}",
        diags
    );
}

#[test]
fn union_diagnostic_message_mentions_multiple_types() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Cat {
    public function purr(): void {}
}
class Dog {
    public function bark(): void {}
}
class Shelter {
    /**
     * @return Cat|Dog
     */
    public function adopt(): Cat|Dog {
        return new Cat();
    }
}

class Test {
    public function run(): void {
        $shelter = new Shelter();
        $pet = $shelter->adopt();
        $pet->fly();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let d = diags
        .iter()
        .find(|d| message_text(&d.message).contains("fly"))
        .expect("expected diagnostic");
    assert!(
        message_text(&d.message).contains("Cat") && message_text(&d.message).contains("Dog"),
        "expected both union member types in message: {}",
        message_text(&d.message)
    );
}

/// When the subject is a union and any branch defines `__call`, the
/// access is dynamically dispatched through that branch at runtime, so
/// it must not be flagged.  This is the Mockery higher-order-message
/// pattern: a fluent method call on a mock return type must not warn.
#[test]
fn no_diagnostic_when_any_union_branch_has_magic_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Normal {
    public function known(): void {}
}
class Dynamic {
    public function __call(string $name, array $args): mixed { return null; }
}

class Test {
    /**
     * @return Normal|Dynamic
     */
    public function get(): Normal|Dynamic { return new Normal(); }

    public function run(): void {
        $x = $this->get();
        $x->anything();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Method dispatched through a union branch's __call must not be flagged, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// stdClass dynamic property chains
// ═══════════════════════════════════════════════════════════════════════════

/// A property assigned `new stdClass()` resolves to stdClass when read
/// again, so a further property access on it is not flagged.
#[test]
fn no_diagnostic_for_nested_stdclass_property_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(): void {
    $settings = new stdClass();
    $settings->cache = new stdClass();
    $settings->cache->ttl = 3600;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for nested stdClass property chain, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_deeply_nested_stdclass_property_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(): void {
    $root = new stdClass();
    $root->a = new stdClass();
    $root->a->b = new stdClass();
    $root->a->b->c = 1;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for deeply nested stdClass property chain, got: {:?}",
        diags
    );
}

/// Reassigning `$s` drops the stale `$s->cache` type, so `$s->cache`
/// resolves against the new object (a typed class here) rather than the
/// stdClass assigned before the reassignment.
#[test]
fn stdclass_property_key_invalidated_on_base_reassignment() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Holder { public ?Holder $cache = null; public int $ttl = 0; }
function test(): void {
    $s = new stdClass();
    $s->cache = new stdClass();
    $s = new Holder();
    echo $s->cache->ttl;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "$s->cache must resolve against Holder (not the stale stdClass), got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// PHPDoc property inheritance
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_phpdoc_property_on_child_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @property string $virtualProp
 */
class Base {
    public function __get(string $name): mixed { return null; }
}

class Child extends Base {}

function test(): void {
    $c = new Child();
    echo $c->virtualProp;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @property inherited on child class, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_phpdoc_property_from_interface() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @property string $name
 */
interface HasName {}

class User implements HasName {
    public function __get(string $n): mixed { return null; }
}

function test(): void {
    $u = new User();
    echo $u->name;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @property declared on an implemented interface, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// PHPDoc virtual members inside type-narrowing contexts
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_phpdoc_members_inside_assert() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @method string getName()
 */
class Entity extends Base {
    public function __call(string $name, array $args): mixed { return null; }
}

class Base {}

class Test {
    public function run(Base $item): void {
        assert($item instanceof Entity);
        echo $item->getName();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @method virtual member after assert instanceof, got: {:?}",
        diags
    );
}

/// `\assert($item instanceof Entity)` — the leading backslash is the
/// global-namespace FQN form.  It should narrow the variable type
/// identically to the unqualified `assert()`.
#[test]
fn no_diagnostic_for_fqn_assert_instanceof() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @method string getName()
 */
class Entity extends Base {
    public function __call(string $name, array $args): mixed { return null; }
}

class Base {}

class Test {
    public function run(Base $item): void {
        \assert($item instanceof Entity);
        echo $item->getName();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for FQN \\assert instanceof narrowing, got: {:?}",
        diags
    );
}

/// Combines FQN `\assert()` narrowing and interleaved
/// array-access/property-chain resolution.
#[test]
fn no_diagnostic_for_fqn_assert_with_interleaved_array_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class FormError {
    public function getMessage(): string { return ''; }
}

class FormChild {
    public function getName(): string { return ''; }
}

/** @var \Iterator<int, mixed> */
$errorIterator = new \ArrayIterator([]);
/** @var FormChild $child */
$child = new FormChild();
/** @var array<string, list<string>> */
$errors = [];

foreach ($errorIterator as $error) {
    \assert(
        $error instanceof FormError,
        'Error is not a FormError!',
    );
    $errors[$child->getName()][] = $error->getMessage();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for FQN \\assert with interleaved array access, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_phpdoc_members_after_instanceof_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @method string getName()
 */
class Entity extends Base {
    public function __call(string $name, array $args): mixed { return null; }
}

class Base {}

class Test {
    public function run(Base $item): void {
        if ($item instanceof Entity) {
            echo $item->getName();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for @method virtual member after if-instanceof narrowing, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Inline `&&` narrowing (instanceof as the LHS of `&&`)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_instanceof_and_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class QueryException extends \Exception {
    public array $errorInfo = [];
}

function test(\Throwable $e): void {
    $e instanceof QueryException && $e->errorInfo;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for && narrowing, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_instanceof_and_chain_in_catch() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class QueryException extends \Exception {
    public array $errorInfo = [];
}

function test(): void {
    try {
        throw new \Exception('fail');
    } catch (\Throwable $e) {
        $e instanceof QueryException && $e->errorInfo;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for && narrowing in catch, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_instanceof_and_chain_method_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class SpecialException extends \Exception {
    public function getDetail(): string { return ''; }
}

function test(\Throwable $e): void {
    $e instanceof SpecialException && $e->getDetail();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for && narrowing with method call, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_instanceof_and_chain_in_if_condition() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class QueryException extends \Exception {
    public array $errorInfo = [];
}

function test(\Throwable $e): void {
    if ($e instanceof QueryException && count($e->errorInfo) > 0) {
        echo 'has errors';
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for && narrowing in if condition, got: {:?}",
        diags
    );
}

/// Real-world repro: instanceof on the LHS of `&&` inside a `return`
/// statement.  The narrowing must propagate through the entire chained
/// `&&` even when wrapped in `return`.
#[test]
fn no_diagnostic_for_instanceof_and_chain_in_return() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class QueryException extends \Exception {
    public array $errorInfo = [];
}

trait UniqueConstraintViolation {
    protected function isUniqueConstraintViolation(\Throwable $exception): bool {
        return $exception instanceof QueryException
            && is_array($exception->errorInfo)
            && count($exception->errorInfo) >= 2
            && ($exception->errorInfo[0] ?? '') === '23000'
            && ($exception->errorInfo[1] ?? 0) === 1062;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for && narrowing in return, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_ternary_instanceof_in_return() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class SpecialException extends \Exception {
    public function getDetail(): string { return ''; }
}

function test(\Throwable $e): string {
    return $e instanceof SpecialException ? $e->getDetail() : 'unknown';
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for ternary instanceof in return, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_chained_and_instanceof() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class DetailedException extends \Exception {
    public string $detail = '';
    public string $context = '';
}

function test(\Throwable $e): void {
    $e instanceof DetailedException && $e->detail !== '' && $e->context !== '';
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for chained && narrowing, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Property chains through nested objects
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_unknown_member_on_property_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function known(): void {}
}
class Outer {
    public Inner $inner;
}

class Test {
    public function run(): void {
        $o = new Outer();
        $o->inner->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")),
        "expected diagnostic for unknown member on property chain, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_valid_property_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function known(): void {}
}
class Outer {
    public Inner $inner;
}

class Test {
    public function run(): void {
        $o = new Outer();
        $o->inner->known();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for valid property chain, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_member_on_method_return_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function known(): void {}
}
class Outer {
    public function getInner(): Inner { return new Inner(); }
}

function test(): void {
    $o = new Outer();
    $o->getInner()->missing();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")),
        "expected diagnostic for unknown member on method return chain, got: {:?}",
        diags
    );
}

#[test]
fn flags_unknown_member_on_virtual_property_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function known(): void {}
}

/**
 * @property Inner $inner
 */
class Outer {
    public function __get(string $name): mixed { return null; }
}

function test(): void {
    $o = new Outer();
    $o->inner->missing();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")),
        "expected diagnostic for unknown member on virtual property chain, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Scalar member access (member access on int/string/bool subjects)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_member_access_on_scalar_property_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public int $value = 0;
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $foo->value->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
    assert!(
        diags
            .iter()
            .any(|d| d.severity == Some(DiagnosticSeverity::Error)),
        "expected ERROR severity for scalar access, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_access_on_string_property_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public string $name = '';
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $foo->name->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_access_on_scalar_method_return() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getCount(): int { return 0; }
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $foo->getCount()->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_method_call_on_scalar_method_return_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function getValue(): string { return ''; }
}

class Middle {
    public function getInner(): Inner { return new Inner(); }
}

class Outer {
    public function getMiddle(): Middle { return new Middle(); }
}

class Test {
    public function run(): void {
        $o = new Outer();
        $o->getMiddle()->getInner()->getValue()->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_method_call_on_scalar_return_typed_param() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getCount(): int { return 0; }
}
function test(Foo $foo): void {
    $foo->getCount()->nonexistent();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_static_method_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public static function getCount(): int { return 0; }
}
class Test {
    public function run(): void {
        Foo::getCount()->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_function_return_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function getNumber(): int { return 42; }
function test(): void {
    getNumber()->nonexistent();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_docblock_return_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    /**
     * @return string
     */
    public function getName() { return ''; }
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $foo->getName()->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_static_return_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getName(): string { return ''; }
}
class Test {
    public function run(): void {
        $foo = new Foo();
        $foo->getName()->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

/// Fluent chains that return `self`/`$this` never resolve to a scalar,
/// so no scalar-access diagnostic should ever fire on them.
#[test]
fn no_scalar_diagnostic_for_class_returning_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Builder {
    public function where(): self { return $this; }
    public function get(): self { return $this; }
}
function test(): void {
    $b = new Builder();
    $b->where()->get();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no scalar access diagnostic for class-returning chain, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_function_returning_class_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getName(): string { return ''; }
}
function createFoo(): Foo { return new Foo(); }
function test(): void {
    createFoo()->getName()->nonexistent();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_array_element_method_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public function getLabel(): string { return ''; }
}

function test(): void {
    /** @var array<int, Item> $items */
    $items = [];
    $items[0]->getLabel()->nonexistent();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_access_on_deeper_method_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function getValue(): int { return 42; }
}
class Outer {
    public function getInner(): Inner { return new Inner(); }
}
class Test {
    public function run(): void {
        $o = new Outer();
        $o->getInner()->getValue()->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_scalar_property_access_on_deeper_method_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public string $label = '';
}
class Outer {
    public function getInner(): Inner { return new Inner(); }
}
class Test {
    public function run(): void {
        $o = new Outer();
        $o->getInner()->label->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_access_on_virtual_scalar_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @property int $age
 * @property string $name
 */
class User {
    public function __get(string $name): mixed { return null; }
}

class Test {
    public function run(): void {
        $u = new User();
        $u->age->nonexistent();
        $u->name->nonexistent2();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic for int virtual property, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_scalar_property_access_itself() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public int $count = 0;
}
function test(): void {
    $f = new Foo();
    echo $f->count;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "scalar property access itself should not be flagged, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Scalar member access on bare variables and typed parameters
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_member_access_on_bare_int_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getCount(): int { return 0; }
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $number = $foo->getCount();
        $number->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic for bare int variable, got: {:?}",
        diags
    );
}

#[test]
fn flags_property_access_on_bare_string_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function getName(): string { return ''; }
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $name = $foo->getName();
        $name->nonexistent;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("string")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic for bare string variable, got: {:?}",
        diags
    );
}

#[test]
fn flags_method_access_on_bare_bool_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function isValid(): bool { return true; }
}

class Test {
    public function run(): void {
        $foo = new Foo();
        $valid = $foo->isValid();
        $valid->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("bool")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic for bare bool variable, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_access_on_scalar_function_return() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function getNumber(): int { return 42; }
class Test {
    public function run(): void {
        $n = getNumber();
        $n->nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic for function return, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_bare_scalar_variable_without_member_access() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(): void {
    $n = 42;
    echo $n;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "bare scalar variable without member access should not produce diagnostic, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_access_on_scalar_typed_parameter() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(int $value): void {
    $value->nonexistent();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("nonexistent")),
        "expected scalar access diagnostic for typed parameter, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Static call (`::`) through a string-typed subject
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_scalar_diagnostic_for_static_call_through_string_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class JobRecord {
    public string $class_name;
}

class Test {
    public function run(JobRecord $job): void {
        $job->class_name::dispatch();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a plain `string` subject accessed via `::` is unverifiable, not a scalar-access \
         error, got: {:?}",
        diags
    );
}

#[test]
fn no_scalar_diagnostic_for_static_call_through_bare_string_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Test {
    public function run(string $className): void {
        $className::dispatch();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a plain `string` variable accessed via `::` is unverifiable, not a scalar-access \
         error, got: {:?}",
        diags
    );
}

/// The PHPDoc refinements of the native scalars and arrays can no more hold
/// an object than the types they refine.
#[test]
fn flags_member_access_on_refined_scalars() {
    for ty in [
        "non-empty-string",
        "non-empty-string|null",
        "numeric-string",
        "lowercase-string&non-empty-string",
        "class-string",
        "int|non-empty-string",
        "positive-int",
        "array-key",
        "scalar",
        "list<int>",
        "non-empty-array<string, int>",
    ] {
        let backend = create_test_backend();
        let text = format!(
            "<?php\n/** @param {ty} $value */\nfunction f($value): void {{\n    $value->nope();\n}}\n"
        );
        let diags = unknown_member_diagnostics(&backend, "file:///test.php", &text);
        let messages: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert_eq!(messages.len(), 1, "`->` on {ty}, got: {messages:?}");
        assert!(
            messages[0].starts_with("Cannot call method nope() on "),
            "`->` on {ty}, got: {messages:?}"
        );
    }
}

#[test]
fn flags_member_access_on_inferred_and_returned_refined_strings() {
    let backend = create_test_backend();
    let text = r#"<?php
class Foo {
    /** @var non-empty-string */
    public string $name = 'a';
    /** @return non-empty-string */
    public function label(): string { return 'a'; }
}
function f(string $s, Foo $foo): void {
    $c = $s . 'x';
    $c->nope();
    $foo->name->nope();
    $foo->label()->nope();
}
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", text);
    let messages: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        [
            "Cannot call method nope() on non-falsy-string",
            "Cannot call method nope() on non-empty-string",
            "Cannot call method nope() on non-empty-string",
        ]
    );
}

/// A string may name a class, so `::` on anything that may be one is
/// unverifiable rather than wrong.
#[test]
fn no_scalar_access_on_static_call_through_possible_class_name() {
    for ty in [
        "non-empty-string",
        "non-empty-string|null",
        "lowercase-string&non-empty-string",
        "class-string",
        "'Nope'|non-empty-string",
        "int|non-empty-string",
        "array-key",
        "scalar",
    ] {
        let backend = create_test_backend();
        let text = format!(
            "<?php\n/** @param {ty} $value */\nfunction f($value): void {{\n    $value::method();\n}}\n"
        );
        let diags = unknown_member_diagnostics(&backend, "file:///test.php", &text);
        assert!(diags.is_empty(), "`::` on {ty}, got: {diags:?}");
    }
}

/// `new (expr)` builds the class the value names: the receiver is the
/// instance, not the class name it was built from.
#[test]
fn member_access_on_instance_of_a_computed_class() {
    let backend = create_test_backend();
    let text = r#"<?php
class Model { public function on(): static { return $this; } }
class Job {
    /** @var class-string<Model> */
    public string $class = Model::class;
    /** @return class-string<Model> */
    public function getClass(): string { return Model::class; }
}
function f(Job $job, string $name): void {
    (new ($job->getClass()))->on();
    (new ($job->getClass())(1))->on()->on();
    (new $job->class)->on();
    (new $job->class(1))->on();
    (new ($name . 'x'))->on();
    (new ($job->getClass()))->first();
    (new ($job->getClass())(1))->second();
    (new $job->class)->third();
}
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", text);
    let messages: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        [
            "Method Model::first() not found",
            "Method Model::second() not found",
            "Method Model::third() not found",
        ]
    );
}

/// A type that may hold an object is left alone.
#[test]
fn no_scalar_access_on_callable_object() {
    let backend = create_test_backend();
    let text = r#"<?php
/** @param callable-object $value */
function f($value): void {
    $value->nope();
}
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

#[test]
fn flags_scalar_access_on_static_call_through_int_variable() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Test {
    public function run(int $value): void {
        $value::method();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("int")
                && message_text(&d.message).contains("method")),
        "an `int` subject can never be a class name, so `::` access must still be flagged, \
         got: {:?}",
        diags
    );
}

#[test]
fn class_string_property_static_call_resolves_against_inner_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Job {
    public static function dispatch(): void {}
}

class JobRecord {
    /** @var class-string<Job> */
    public string $class_name;
}

class Test {
    public function run(JobRecord $job): void {
        $job->class_name::nonexistent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("nonexistent")),
        "a `class-string<T>` property accessed via `::` should resolve against `T`, got: {:?}",
        diags
    );
}

/// A `class-string<T>` parameter holds a name, so `->` on it fails whatever
/// `T` declares, while `::` and `new` go through the class it names.
#[test]
fn class_string_parameter_has_no_instance_members() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public int $size = 1;
    public function bar(): void {}
    public static function make(): Foo { return new Foo(); }
}
class Baz {
    public function bar(): void {}
}

/** @param class-string<Foo> $class */
function one(string $class): void {
    $class->bar();
    $class->nope();
    echo $class->size;
    $class::make()->bar();
    (new $class())->bar();
    $class::missing();
}

/** @param class-string<Foo|Baz> $class */
function either(string $class): void {
    $class->bar();
    (new $class())->bar();
}

/**
 * @template T of Foo
 * @param class-string<T> $class
 */
function bounded(string $class): void {
    $class->bar();
    $class::make()->bar();
}

/** @param class-string<Foo>|Foo $class */
function nameOrInstance(string|Foo $class): void {
    $class->bar();
}

$closure = /** @param class-string<Foo> $class */ function (string $class): void {
    $class->bar();
    $class::make()->bar();
};
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec![
            "Cannot call method bar() on class-string<Foo>",
            "Cannot call method nope() on class-string<Foo>",
            "Cannot access property $size on class-string<Foo>",
            "Method Foo::missing() not found",
            "Cannot call method bar() on class-string<Foo>|class-string<Baz>",
            "Cannot call method bar() on class-string<T>",
            "Cannot call method bar() on class-string<Foo>",
        ]
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Unknown class parameter / return types
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn flags_member_access_on_unknown_class_parameter() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(NonExistentClass $obj): void {
    $obj->doSomething();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.iter().any(|d| {
            message_text(&d.message).contains("doSomething")
                && message_text(&d.message).contains("NonExistentClass")
        }),
        "expected diagnostic for unknown class parameter, got: {:?}",
        diags
    );
}

#[test]
fn flags_member_access_on_unknown_return_type_function() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/** @return NonExistentClass */
function createObj() { return new stdClass; }
function test(): void {
    $obj = createObj();
    $obj->doSomething();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags.is_empty(),
        "expected diagnostic for unknown return type, got: {:?}",
        diags
    );
}

#[test]
fn no_unknown_class_diagnostic_for_mixed_parameter() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(mixed $obj): void {
    $obj->doSomething();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for mixed parameter, got: {:?}",
        diags
    );
}

#[test]
fn no_unknown_class_diagnostic_for_truthy_mixed_value() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function make() { return null; }
function test(mixed $obj): void {
    if (!$obj) {
        return;
    }
    $obj->doSomething();
    $made = make();
    if ($made) {
        $made->doSomething();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for a truthy mixed value, got: {:?}",
        diags
    );
}

#[test]
fn no_unknown_class_diagnostic_for_class_string_parameter() {
    let backend = create_test_backend_with_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @param class-string<BackedEnum> $enum
 */
function test(string $enum): void {
    $enum::from('test');
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for class-string parameter, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Array shape / type-alias object values
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_type_alias_array_shape_object_value() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Service {
    public function getName(): string { return ''; }
}

class Factory {
    /**
     * @return array{service: Service, name: string}
     */
    public function create(): array { return []; }
}

class Test {
    public function run(): void {
        $f = new Factory();
        $result = $f->create();
        $result['service']->getName();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for array shape object value, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_multiple_type_alias_object_values() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class UserService {
    public function findAll(): array { return []; }
}

class PostService {
    public function findRecent(): array { return []; }
}

class Container {
    /**
     * @return array{users: UserService, posts: PostService}
     */
    public function services(): array { return []; }
}

class Test {
    public function run(): void {
        $c = new Container();
        $services = $c->services();
        $services['users']->findAll();
        $services['posts']->findRecent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for multiple array shape object values, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_inline_array_element_function_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public function process(): void {}
}

function getItems(): array {
    /** @var Item[] */
    return [];
}

function test(): void {
    getItems()[0]->process();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for inline array element function call, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_when_member_exists_on_pre_resolved_base_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Builder {
    public function where(): self { return $this; }
    public function get(): array { return []; }
}
function test(): void {
    $b = new Builder();
    $b->where();
    $b->get();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for existing methods, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// @see tag references
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_see_tag_method_reference() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}

    /**
     * @see Foo::bar()
     */
    public function test(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for @see tag method reference, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_see_tag_constant_reference() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    const BAR = 1;

    /**
     * @see Foo::BAR
     */
    public function test(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for @see tag constant reference, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_see_tag_hash_fragment_reference() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}

    /**
     * @see Foo#bar
     */
    public function test(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for @see tag hash-fragment reference, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_inline_see_tag_method_reference() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): void {}

    /**
     * This delegates to {@see Foo::bar()}.
     */
    public function test(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for inline @see reference, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Namespaced stub class member / conditional $this return
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_namespaced_stub_class_member() {
    let mut stubs: std::collections::HashMap<&'static str, &'static str> =
        std::collections::HashMap::new();
    stubs.insert(
        "Ns\\StubClass",
        r#"<?php
namespace Ns;
class StubClass {
    public function stubMethod(): void {}
}
"#,
    );
    let backend = phpantom_lsp::Backend::new_test_with_stubs(stubs);
    let uri = "file:///test.php";
    let text = r#"<?php
use Ns\StubClass;

function test(StubClass $obj): void {
    $obj->stubMethod();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostic for namespaced stub class member, got: {:?}",
        diags
    );
}

#[test]
fn no_false_positive_on_conditional_this_return_in_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Builder {
    /**
     * @return $this
     */
    public function where(): static { return $this; }

    public function get(): array { return []; }
}
class Test {
    public function run(): void {
        $b = new Builder();
        $b->where()->get();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no false positive on conditional $this return chain, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Cross-method / cross-function subject-cache scope isolation
// ═══════════════════════════════════════════════════════════════════════════

/// The subject resolution cache must be scoped to the enclosing method,
/// not just the enclosing class.  Two methods in the same class that
/// both use `$order->` must not share a cache entry when `$order` has a
/// completely different type in each method.
#[test]
fn no_false_positive_when_same_var_has_different_type_in_different_methods() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class OrderA {
    public function propOnA(): void {}
}
class OrderB {
    public function propOnB(): void {}
}
class Service {
    public function handleA(OrderA $order): void {
        $order->propOnA();
    }
    public function handleB(OrderB $order): void {
        $order->propOnB();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no false positives when same-named variable has different types \
         in different methods, got: {:?}",
        diags
    );
}

/// Same bug as the class-method variant, but with top-level functions
/// instead of methods.
#[test]
fn no_false_positive_same_var_different_type_top_level_functions() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Alpha {
    public function alphaMethod(): void {}
}
class Beta {
    public function betaMethod(): void {}
}
function first(Alpha $x): void {
    $x->alphaMethod();
}
function second(Beta $x): void {
    $x->betaMethod();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no false positives for same-named variable in different \
         top-level functions, got: {:?}",
        diags
    );
}

/// The flip side: a member that IS valid in one method must still be
/// flagged as unknown in another method where the variable has a
/// different type that lacks the member.
#[test]
fn flags_unknown_member_despite_valid_in_other_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class HasFoo {
    public function foo(): void {}
}
class NoFoo {
    public function bar(): void {}
}
class Service {
    public function a(HasFoo $x): void {
        $x->foo();
    }
    public function b(NoFoo $x): void {
        $x->foo();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("foo")
                && message_text(&d.message).contains("NoFoo")),
        "expected diagnostic for foo() on NoFoo in method b(), got: {:?}",
        diags
    );
    let foo_diags: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("foo"))
        .collect();
    assert_eq!(
        foo_diags.len(),
        1,
        "expected exactly one 'foo' diagnostic (in method b), got: {:?}",
        foo_diags
    );
}

/// When a method parameter is reassigned mid-body, subsequent accesses
/// must resolve against the new type, not the original parameter type.
#[test]
fn no_false_positive_when_parameter_is_reassigned() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class UploadedFile {
    public string $originalName;
}
class FileModel {
    public int $id;
    public string $name;
}
class Result {
    public function getFile(): FileModel { return new FileModel(); }
}
class FileUploadService {
    public function uploadFile(UploadedFile $file): void {
        $file->originalName;
        $result = new Result();
        $file = $result->getFile();
        $file->id;
        $file->name;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no false positives when parameter is reassigned mid-body, got: {:?}",
        diags
    );
}

/// The flip side: after reassignment, members from the NEW type that
/// don't exist should still be flagged.
#[test]
fn flags_unknown_member_after_reassignment() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class TypeA {
    public function onlyOnA(): void {}
}
class TypeB {
    public function onlyOnB(): void {}
}
class Service {
    public function process(TypeA $var): void {
        $var->onlyOnA();
        $var = new TypeB();
        $var->onlyOnA();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("onlyOnA")
                && message_text(&d.message).contains("TypeB")),
        "expected diagnostic for onlyOnA() on TypeB after reassignment, got: {:?}",
        diags
    );
    let relevant: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("onlyOnA"))
        .collect();
    assert_eq!(
        relevant.len(),
        1,
        "expected exactly one 'onlyOnA' diagnostic (after reassignment), got: {:?}",
        relevant
    );
}

/// `$found = null; foreach (...) { $found = $pen; } $found->write()` must
/// not produce a scalar_member_access diagnostic when the foreach value
/// variable has a known type.
#[test]
fn no_false_positive_null_init_foreach_var_to_var_reassign() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Pen {
    public function write(): void {}
    public function color(): string { return ''; }
}
class Svc {
    /** @param list<Pen> $pens */
    public function find(array $pens): void {
        $found = null;
        foreach ($pens as $pen) {
            if ($pen->color() === 'blue') {
                $found = $pen;
            }
        }
        if ($found) {
            $found->write();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $found->write() after foreach reassign, got: {:?}",
        scalar_diags
    );
    let unknown_diags: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("write"))
        .collect();
    assert!(
        unknown_diags.is_empty(),
        "should not flag unknown member 'write' on $found after foreach reassign, got: {:?}",
        unknown_diags
    );
}

/// `$valid = null; foreach (...) { if (...) { $valid = $item; break; } }`
/// `if (!$valid) { return ...; } $valid->details` must not produce a
/// scalar_member_access diagnostic.  The guard clause strips null from
/// the scope, leaving only the class type.  Exercises the forward-walker
/// scope cache.
#[test]
fn no_false_positive_null_init_foreach_guard_clause_early_return() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Mandate {
    public object $details;
    public function isInvalid(): bool { return false; }
}
class Client {
    /** @return mixed */
    public function getMandates(): mixed { return []; }
}
class Svc {
    public function check(): ?object {
        $client = new Client();
        $mandates = $client->getMandates();
        $validMandate = null;
        /** @var Mandate $mandate */
        foreach ($mandates as $mandate) {
            if (!$mandate->isInvalid()) {
                $validMandate = $mandate;
                break;
            }
        }

        if (!$validMandate) {
            return null;
        }

        $details = $validMandate->details;
        return $details;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $validMandate->details after guard clause, got: {:?}",
        scalar_diags
    );
}

/// `fn($x) => $x instanceof Foo && $x->method()` — an untyped arrow
/// function parameter narrowed by an earlier `&&` conjunct must be
/// visible to the member access in a later conjunct, when the
/// forward-walker scope cache is active.
#[test]
fn arrow_fn_param_narrowed_by_and_instanceof_scope_cache() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Collection {
    public function contains($x): bool { return true; }
}
class Svc {
    public function run(): void {
        $faq1 = 1;
        $cb = fn($faqs) => $faqs instanceof Collection && $faqs->contains($faq1);
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "arrow-fn param narrowed by `&&` instanceof should resolve, got: {:?}",
        diags
    );
}

/// Same scenario, but through the plain (non-scope-cache) diagnostic
/// path, to prove the narrowing works uniformly across both.
#[test]
fn arrow_fn_param_narrowed_by_and_instanceof_fresh_path() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Collection {
    public function contains($x): bool { return true; }
}
class Svc {
    public function run(): void {
        $faq1 = 1;
        $cb = fn($faqs) => $faqs instanceof Collection && $faqs->contains($faq1);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "arrow-fn param narrowed by `&&` instanceof should resolve (fresh path), got: {:?}",
        diags
    );
}

/// Direct instantiation inside a foreach body (no var-to-var).
#[test]
fn no_false_positive_null_init_foreach_direct_reassign() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Transaction {
    public function commit(): void {}
}
class Svc {
    /** @param list<string> $items */
    public function process(array $items): void {
        $tx = null;
        foreach ($items as $item) {
            $tx = new Transaction();
        }
        if ($tx) {
            $tx->commit();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let bad_diags: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("commit") || message_text(&d.message).contains("null")
        })
        .collect();
    assert!(
        bad_diags.is_empty(),
        "should not flag commit() or scalar null after foreach reassign, got: {:?}",
        bad_diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Negative narrowing after early return (guard clauses)
// ═══════════════════════════════════════════════════════════════════════════

/// After `if ($value instanceof Stringable) { return; }`, the variable
/// should be narrowed to exclude Stringable.  Inside a subsequent
/// `if ($value instanceof BackedEnum)` block, `$value` must resolve to
/// BackedEnum (not Stringable).
#[test]
fn no_false_positive_after_guard_clause_excludes_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Stringable {
    public function __toString(): string;
}
interface BackedEnum {
    public readonly int|string $value;
}

class Svc {
    public static function toString(mixed $value): string
    {
        if ($value instanceof Stringable) {
            return $value->__toString();
        }
        if ($value instanceof BackedEnum) {
            $value = $value->value;
        }
        return '';
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("value")
                && message_text(&d.message).contains("Stringable")
        })
        .collect();
    assert!(
        bad.is_empty(),
        "should not flag 'value' on Stringable after guard clause excludes it, got: {:?}",
        bad
    );
}

/// Multiple sequential guard clauses should each exclude their type
/// from subsequent code.
#[test]
fn no_false_positive_sequential_instanceof_guards() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Alpha {
    public function alphaMethod(): void;
}
interface Beta {
    public function betaMethod(): void;
}
class Gamma {
    public function gammaMethod(): void {}
}

class Svc {
    public function test(Alpha|Beta|Gamma $x): void
    {
        if ($x instanceof Alpha) {
            return;
        }
        if ($x instanceof Beta) {
            return;
        }
        $x->gammaMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("gammaMethod")
                && (message_text(&d.message).contains("Alpha")
                    || message_text(&d.message).contains("Beta"))
        })
        .collect();
    assert!(
        bad.is_empty(),
        "should not flag gammaMethod after two guard clauses exclude Alpha and Beta, got: {:?}",
        bad
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// self:: / static:: enum case value/name access
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_self_enum_case_value() {
    let backend = create_test_backend_with_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
enum SizeUnit: string {
    case pcs = 'pcs';
    case pair = 'pair';
    case g = 'g';

    public function translation(): string {
        return self::pcs->value;
    }

    public static function units(): array {
        return [
            self::pcs->value,
            self::pair->value,
            self::g->value,
        ];
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for self::case->value, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_static_enum_case_value() {
    let backend = create_test_backend_with_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Currency: string {
    case USD = 'usd';
    case EUR = 'eur';

    public static function defaults(): array {
        return [static::USD->value];
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for static::case->value, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_self_enum_case_name() {
    let backend = create_test_backend_with_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
enum Color: int {
    case Red = 1;
    case Blue = 2;

    public function label(): string {
        return self::Red->name;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostics expected for self::case->name, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// ArrayAccess-implementing collections and parent static return chains
// ═══════════════════════════════════════════════════════════════════════════

/// `$obj->prop['key']` where `prop` is a collection class with
/// `@extends DataCollection<string, Day>` should resolve the bracket
/// access to the element type.
#[test]
fn no_diagnostic_for_property_chain_array_access_on_collection() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Day {
    public string $from;
    public string $to;
}

/**
 * @template TKey of array-key
 * @template TValue
 * @implements \ArrayAccess<TKey, TValue>
 */
class DataCollection implements \ArrayAccess {
    /** @return TValue */
    public function offsetGet(mixed $offset): mixed {}
    public function offsetExists(mixed $offset): bool {}
    public function offsetSet(mixed $offset, mixed $value): void {}
    public function offsetUnset(mixed $offset): void {}
}

/**
 * @extends DataCollection<string, Day>
 */
class OpeningHours extends DataCollection {}

class ServicePoint {
    public ?OpeningHours $opening_hours;
}

function test(ServicePoint $sp): void {
    $day = $sp->opening_hours['monday'] ?? null;
    if ($day !== null) {
        $day->from;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for property chain array access on collection, got: {:?}",
        diags
    );
}

/// `parent::method()` should resolve the return type from the parent
/// class so that member access on the result works.
#[test]
fn no_diagnostic_for_parent_static_call_return_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Response {
    public function status(): int { return 200; }
    public function body(): string { return ''; }
}

class BaseConnector {
    protected function call(string $endpoint): Response
    {
        return new Response();
    }
}

class LoggedConnection extends BaseConnector {
    protected function call(string $endpoint): Response
    {
        $response = parent::call($endpoint);
        $response->status();
        $response->body();
        return $response;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for parent::call() return type chain, got: {:?}",
        diags
    );
}

/// Bracket access on a class implementing `ArrayAccess` without concrete
/// generic annotations should NOT resolve to the container class
/// itself, including when `ArrayAccess` is implemented on a parent
/// class rather than the concrete subclass.
#[test]
fn flags_member_on_array_access_subclass_without_generics() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Tests;

use ArrayAccess;

class Container2 implements ArrayAccess
{
    public function offsetExists($offset): bool
    {
        return false;
    }

    public function offsetGet($offset): mixed
    {
        return '';
    }

    public function offsetSet($offset, $value): void
    {
    }

    public function offsetUnset($offset): void
    {
    }
}

class Application2 extends Container2
{
}

class TestCase
{
    public function defineEnvironment(): void
    {
        $test4 = new Application2();
        $test4['config']->set('logging.channels.stack.channels', ['stderr']);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("Application2")),
        "should not report 'set' as missing on Application2 — bracket access returns mixed, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Assignment inside `if`/`while` conditions
// ═══════════════════════════════════════════════════════════════════════════

/// Variables assigned inside `if` conditions should resolve in the body.
#[test]
fn assignment_in_if_condition_resolves_in_body() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class AdminUser {
    public function assignRole(string $role): void {}
    /** @return ?static */
    public static function first(): ?static { return new static(); }
}
function test(string $role): void {
    if ($admin = AdminUser::first()) {
        $admin->assignRole($role);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("assignRole")
                || message_text(&d.message).contains("admin")
        })
        .collect();
    assert!(
        bad.is_empty(),
        "should resolve $admin from if-condition assignment, got: {:?}",
        bad
    );
}

/// Assignment inside comparison `if (($x = expr()) !== null)` should
/// resolve.
#[test]
fn assignment_in_if_condition_with_comparison() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Conn {
    public function query(string $sql): void {}
}
function getConn(): ?Conn { return new Conn(); }
function test(): void {
    if (($conn = getConn()) !== null) {
        $conn->query('SELECT 1');
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("query") || message_text(&d.message).contains("conn")
        })
        .collect();
    assert!(
        bad.is_empty(),
        "should resolve $conn from if-condition assignment with !== null, got: {:?}",
        bad
    );
}

/// Assignment in `while` condition should resolve in the loop body.
#[test]
fn assignment_in_while_condition_resolves_in_body() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Row {
    public function toArray(): array { return []; }
}
function nextRow(): ?Row { return new Row(); }
function test(): void {
    while ($row = nextRow()) {
        $row->toArray();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let bad: Vec<_> = diags
        .iter()
        .filter(|d| {
            message_text(&d.message).contains("toArray") || message_text(&d.message).contains("row")
        })
        .collect();
    assert!(
        bad.is_empty(),
        "should resolve $row from while-condition assignment, got: {:?}",
        bad
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Chain error propagation (broken links suppress downstream links)
// ═══════════════════════════════════════════════════════════════════════════

/// `$m->callHome()->callMom()->callDad()` — only `callHome` should be
/// flagged; `callMom` and `callDad` are downstream of the break.
#[test]
fn chain_propagation_flags_only_first_broken_method() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Machine {
    public function knownMethod(): self { return $this; }
}

function test(): void {
    $m = new Machine();
    $m->callHome()->callMom()->callDad();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (first broken link only), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("callHome"),
        "expected diagnostic for callHome, got: {:?}",
        diags[0].message
    );
}

/// `$m->callHome(); $m->callMom();` — separate statements, both should
/// be flagged independently.
#[test]
fn chain_propagation_separate_statements_flag_both() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Machine {
    public function knownMethod(): self { return $this; }
}

function test(): void {
    $m = new Machine();
    $m->callHome();
    $m->callMom();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        2,
        "expected 2 diagnostics (separate statements), got: {:?}",
        diags
    );
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().any(|m| m.contains("callHome")),
        "expected callHome diagnostic"
    );
    assert!(
        messages.iter().any(|m| m.contains("callMom")),
        "expected callMom diagnostic"
    );
}

/// `$user->getAge()->value->deep` — only `->value` should be flagged
/// (scalar access on int); `->deep` is downstream of the scalar break.
#[test]
fn chain_propagation_scalar_suppresses_downstream() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class User {
    public function getAge(): int { return 30; }
}

function test(): void {
    $user = new User();
    $user->getAge()->value->deep;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (scalar access only), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("int"),
        "expected scalar type 'int' in message, got: {:?}",
        diags[0].message
    );
}

/// `$o->getInner()->fakeMethod()->next()` — only `fakeMethod` should be
/// flagged; `next()` is downstream.
#[test]
fn chain_propagation_second_link_broken_suppresses_rest() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function known(): void {}
}
class Outer {
    public function getInner(): Inner { return new Inner(); }
}

function test(): void {
    $o = new Outer();
    $o->getInner()->fakeMethod()->next()->deep();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (first broken link), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("fakeMethod"),
        "expected diagnostic for fakeMethod, got: {:?}",
        diags[0].message
    );
}

/// `$o->getMiddle()->getInner()->getValue()->nonexistent()->another()` —
/// only `nonexistent()` should be flagged (scalar access on string).
#[test]
fn chain_propagation_scalar_method_return_suppresses_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function getValue(): string { return ''; }
}

class Middle {
    public function getInner(): Inner { return new Inner(); }
}

class Outer {
    public function getMiddle(): Middle { return new Middle(); }
}

class Test {
    public function run(): void {
        $o = new Outer();
        $o->getMiddle()->getInner()->getValue()->nonexistent()->another();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (scalar access), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("nonexistent"),
        "expected diagnostic for nonexistent, got: {:?}",
        diags[0].message
    );
}

/// A broken property `value` must not suppress a separate property
/// `value_extra` on the same subject (no accidental prefix matching).
#[test]
fn chain_propagation_property_does_not_match_longer_name() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public int $value = 0;
    public string $value_extra = '';
}

function test(): void {
    $f = new Foo();
    $f->value->nope;
    $f->value_extra->nope;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        2,
        "expected 2 diagnostics (value and value_extra are independent), got: {:?}",
        diags
    );
}

/// `Foo::create()->unknown()->next()` — only `unknown()` should be
/// flagged; `next()` is downstream.
#[test]
fn chain_propagation_static_method_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public static function create(): self { return new self(); }
    public function known(): self { return $this; }
}

function test(): void {
    Foo::create()->unknown()->next();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (first broken link), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("unknown"),
        "expected diagnostic for unknown, got: {:?}",
        diags[0].message
    );
}

/// `$m?->callHome()?->callMom()` — only `callHome` should be flagged.
#[test]
fn chain_propagation_null_safe_operator() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Machine {
    public function knownMethod(): self { return $this; }
}

function test(?Machine $m): void {
    $m?->callHome()?->callMom();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (null-safe chain), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("callHome"),
        "expected diagnostic for callHome, got: {:?}",
        diags[0].message
    );
}

/// `$s?->foo` on a variable narrowed to exactly `null` must not be
/// flagged: `?->` short-circuits to `null` without touching the member,
/// unlike plain `->` which the scalar_member_access diagnostic exists to
/// catch.
#[test]
fn no_scalar_member_access_on_nullsafe_access_to_null_typed_subject() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(?string $s): void {
    if ($s === null) {
        echo $s?->foo;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "should not flag scalar_member_access on $s?->foo when $s is narrowed to null, got: {:?}",
        diags
    );
}

/// The method-call spelling of the case above: `$s?->foo()` never calls
/// `foo` when `$s` is `null`, while plain `->` on the same subject is
/// still flagged.
#[test]
fn no_scalar_member_access_on_nullsafe_call_on_null_typed_subject() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(?string $s): void {
    if ($s === null) {
        echo $s?->foo();
        echo $s->bar();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        vec!["Cannot call method bar() on null"],
        "only the plain `->` call should be flagged, got: {:?}",
        diags
    );
}

/// A `Closure(...): T` signature is still an instance of the `Closure`
/// class, so its real methods (`__invoke`, `bindTo`, `call`, …) resolve
/// through `?->` and `->` alike instead of being reported as member
/// access on a scalar.
#[test]
fn no_scalar_member_access_on_typed_closure_methods() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
declare(strict_types=1);
namespace Repro;
final class ClosureInvoke
{
    /** @param (\Closure(): void)|null $then */
    public function run(?\Closure $then): void
    {
        $then?->__invoke();
    }

    /** @param \Closure(int): string $map */
    public function map(\Closure $map): string
    {
        $map->bindTo(null);
        $map->call($this, 1);
        return $map->__invoke(1);
    }

    public function plain(\Closure $c): void
    {
        $c->__invoke();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Closure methods on a typed closure should resolve, got: {:?}",
        diags
            .iter()
            .map(|d| (d.range.start.line, &d.code, &d.message))
            .collect::<Vec<_>>()
    );
}

/// A method `Closure` does not declare is still reported on a typed
/// closure — as an unknown member of `Closure`, not as scalar access.
#[test]
fn flags_unknown_method_on_typed_closure() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
final class ClosureInvoke
{
    /** @param \Closure(): void $then */
    public function run(\Closure $then): void
    {
        $then->noSuchMethod();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "expected one diagnostic, got: {:?}", diags);
    assert_eq!(
        diags[0].code,
        Some(Code::String("unknown_member".to_string())),
        "expected unknown_member, got: {:?}",
        diags[0]
    );
    assert!(
        message_text(&diags[0].message).contains("noSuchMethod")
            && message_text(&diags[0].message).contains("Closure"),
        "expected noSuchMethod on Closure, got: {:?}",
        diags[0].message
    );
}

/// A property or a method typed only by its docblock as a closure
/// signature reaches the member check through its declared type rather than
/// a resolved class: that type is the `Closure` class too, not a scalar.
#[test]
fn no_scalar_member_access_on_docblock_typed_closure_property_or_return() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
final class Deferred
{
    /** @var \Closure(): void */
    private $then;

    /** @return \Closure(int): string */
    private function make()
    {
        return static fn (int $n): string => (string) $n;
    }

    public function run(): void
    {
        $this->then->bindTo(null);
        $this->make()->__invoke(1);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a docblock closure signature has the Closure methods, got: {:?}",
        diags
    );
}

/// A plain `callable` property may hold a string or an array: it has no
/// members, and calling one on it is still reported.
#[test]
fn flags_member_access_on_docblock_typed_callable_property() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
final class Deferred
{
    /** @var callable(): void */
    private $then;

    public function run(): void
    {
        $this->then->__invoke();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "expected one diagnostic, got: {:?}", diags);
    assert_eq!(
        diags[0].code,
        Some(Code::String("scalar_member_access".to_string())),
        "expected scalar_member_access, got: {:?}",
        diags[0]
    );
}

/// `$this->unknownMethod()->next()` inside a class — only
/// `unknownMethod` should be flagged.
#[test]
fn chain_propagation_this_method_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function test(): void {
        $this->unknownMethod()->next()->deep();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic ($this chain), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("unknownMethod"),
        "expected diagnostic for unknownMethod, got: {:?}",
        diags[0].message
    );
}

/// `$o->getInner()->label->nonexistent->deep` — only `->nonexistent`
/// should be flagged (scalar access on string from label).
#[test]
fn chain_propagation_property_chain_suppresses_downstream() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public string $label = '';
}
class Outer {
    public function getInner(): Inner { return new Inner(); }
}
class Test {
    public function run(): void {
        $o = new Outer();
        $o->getInner()->label->nonexistent->deep;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (scalar property access), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("nonexistent")
            || message_text(&diags[0].message).contains("string"),
        "expected diagnostic about scalar access on string, got: {:?}",
        diags[0].message
    );
}

/// `$o->getInner()::staticMissing()->next()` — only `staticMissing`
/// should be flagged.
#[test]
fn chain_propagation_mixed_arrow_and_static_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Inner {
    public function known(): void {}
}
class Outer {
    public function getInner(): Inner { return new Inner(); }
}

function test(): void {
    $o = new Outer();
    $o->getInner()::staticMissing()->next();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "expected exactly 1 diagnostic (first broken static link), got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("staticMissing"),
        "expected diagnostic for staticMissing, got: {:?}",
        diags[0].message
    );
}

/// Errors inside closure/arrow-function arguments are independent
/// expressions — they must NOT be suppressed by a broken link in the
/// outer chain.
#[test]
fn chain_propagation_does_not_suppress_errors_inside_closure_arguments() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Joe {
    public function where(callable $cb): self { return $this; }
}

class ShowThisError {
    public function valid(): void {}
}

function test(): void {
    $joe = new Joe();
    $showThisError = new ShowThisError();
    $joe::whereInvalid()->where(fn() => $showThisError->unknown())->hideMe()->hideMe();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().any(|m| m.contains("whereInvalid")),
        "expected diagnostic for whereInvalid (outer chain), got: {:?}",
        messages
    );
    assert!(
        messages.iter().any(|m| m.contains("unknown")),
        "expected diagnostic for unknown (inside closure), got: {:?}",
        messages
    );
    assert!(
        !messages.iter().any(|m| m.contains("hideMe")),
        "hideMe should be suppressed (downstream of whereInvalid), got: {:?}",
        messages
    );
    assert_eq!(
        diags.len(),
        2,
        "expected exactly 2 diagnostics (whereInvalid + unknown), got: {:?}",
        messages
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// `&&` short-circuit null narrowing (distinct from instanceof narrowing)
// ═══════════════════════════════════════════════════════════════════════════

/// `$lastPaidEnd !== null && $lastPaidEnd->diffInDays(…)` must not
/// produce a scalar_member_access diagnostic.  The `!== null` check on
/// the left side of `&&` should narrow away `null` for the right side.
#[test]
fn no_false_positive_and_short_circuit_null_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Carbon {
    public function diffInDays(Carbon $other): int { return 0; }
    public function startOfDay(): static { return $this; }
}
class Period {
    public Carbon $ending;
}
class Svc {
    /** @param list<Period> $periods */
    public function gaps(array $periods): void {
        $lastPaidEnd = null;
        $periodStart = new Carbon();
        foreach ($periods as $period) {
            if ($lastPaidEnd !== null && $lastPaidEnd->diffInDays($periodStart) > 0) {
                // should not report: Cannot call method diffInDays() on null
            }
            $lastPaidEnd = $period->ending->startOfDay();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $lastPaidEnd->diffInDays() after !== null guard in &&, got: {:?}",
        scalar_diags
    );
}

/// Variant: bare truthy check `$var && $var->method()`.
#[test]
fn no_false_positive_and_short_circuit_truthy_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Logger {
    public function log(string $msg): void {}
}
class Svc {
    public function run(): void {
        $logger = null;
        if (rand(0,1)) {
            $logger = new Logger();
        }
        $logger && $logger->log('hello');
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $logger->log() after truthy guard in &&, got: {:?}",
        scalar_diags
    );
}

/// Variant: chained `&&` with a null check as the first operand.
/// `$a !== null && $b !== null && $a->method()` — the null check for
/// `$a` is two levels up in the `&&` chain.
#[test]
fn no_false_positive_chained_and_null_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): int { return 0; }
}
class Svc {
    public function test(): void {
        $a = null;
        $b = null;
        if (rand(0,1)) { $a = new Foo(); }
        if (rand(0,1)) { $b = new Foo(); }
        if ($a !== null && $b !== null && $a->bar() > 0) {
            // both $a and $b are non-null here
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $a->bar() in chained && with null guards, got: {:?}",
        scalar_diags
    );
}

/// Variant: three null-init vars with a compound `&&` guard, member
/// access on the third var inside the if-body (not inside the
/// condition).
#[test]
fn no_false_positive_if_body_triple_null_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): int { return 0; }
    public function baz(): static { return $this; }
}
class Svc {
    public function test(): void {
        $x = null;
        $y = null;
        $z = null;
        if (rand(0,1)) { $x = new Foo(); }
        if (rand(0,1)) { $y = new Foo(); }
        if (rand(0,1)) { $z = new Foo(); }
        if ($x !== null && $y !== null && $z !== null && $x->baz()->bar() > 0) {
            $z->bar();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $z->bar() inside if-body after triple && null guard, got: {:?}",
        scalar_diags
    );
}

/// Variant: the null check in the if-condition narrows inside the
/// then-body for a *different* variable in the same `&&` chain.
#[test]
fn no_false_positive_if_body_null_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function bar(): int { return 0; }
}
class Svc {
    public function test(): void {
        $a = null;
        $b = null;
        if (rand(0,1)) { $a = new Foo(); }
        if (rand(0,1)) { $b = new Foo(); }
        if ($a !== null && $b !== null && $a->bar() > 0) {
            $b->bar();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $b->bar() inside if-body after && null guard, got: {:?}",
        scalar_diags
    );
}

/// Variant: `&&` inside a ternary condition in a `return` statement.
#[test]
fn no_false_positive_ternary_wrapped_and_null_narrowing() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public function val(): int { return 0; }
}
class Svc {
    public function test(): int {
        $c = null;
        if (rand(0,1)) { $c = new Foo(); }
        return $c !== null && $c->val() > 5 ? 1 : 0;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $c->val() inside ternary-wrapped &&, got: {:?}",
        scalar_diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// __call chain continuation
// ═══════════════════════════════════════════════════════════════════════════

/// When a class defines `__call` with a typed return, the dispatched
/// method is valid PHP and must not be flagged.  Known methods after it
/// resolve through the `__call` return type.
#[test]
fn magic_call_chain_not_flagged_and_continues() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class AppleCart {
    public function getApples(): array { return []; }
}
class Builder {
    public function __call(string $name, array $args): static { return $this; }
    public function first(): AppleCart { return new AppleCart(); }
}
class Svc {
    public function run(): void {
        $b = new Builder();
        $b->doesntExist()->first()->getApples();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "doesntExist() is dispatched through __call (returns static), so nothing should be flagged, got: {:?}",
        diags
    );
}

/// Multiple `__call`-dispatched methods in a chain are all valid and
/// none should be flagged; known methods between and after them resolve
/// through the `__call` return type.
#[test]
fn magic_call_chain_multiple_dynamic_methods_not_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class AppleCart {
    public function getApples(): array { return []; }
}
class Builder {
    public function __call(string $name, array $args): static { return $this; }
    public function first(): AppleCart { return new AppleCart(); }
}
class Svc {
    public function run(): void {
        $b = new Builder();
        $b->doesntExist()->first()->getApples();
        $b->doesntExist()->alsoDoesntExist()->first()->getApples();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Dynamic methods dispatched through __call must not be flagged, got: {:?}",
        diags
    );
}

/// When `__call` returns a concrete type (not self/static), the
/// dispatched method is not flagged and the chain resolves to that type
/// afterwards.
#[test]
fn magic_call_concrete_return_continues_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Result {
    public function getData(): array { return []; }
}
class Proxy {
    public function __call(string $name, array $args): Result { return new Result(); }
}
class Svc {
    public function run(): void {
        $p = new Proxy();
        $p->anything()->getData();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "anything() dispatches through __call (returns Result), getData() resolves — nothing to flag, got: {:?}",
        diags
    );
}

/// When `__call` returns `mixed`, the dispatched method is still not
/// flagged.  The chain type becomes `mixed`, so downstream accesses are
/// simply unverifiable rather than flagged as unknown members.
#[test]
fn magic_call_mixed_return_not_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Loose {
    public function __call(string $name, array $args): mixed { return null; }
}
class Svc {
    public function run(): void {
        $l = new Loose();
        $l->unknown()->somethingElse();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("unknown")),
        "unknown() is dispatched through __call and must not be flagged, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Variable reassignment tracking inside try/catch blocks
// ═══════════════════════════════════════════════════════════════════════════

/// When a variable is reassigned inside a `try` block, accesses after
/// the reassignment (still inside the try) should resolve against the
/// new type, not the original.
#[test]
fn no_false_positive_when_variable_reassigned_inside_try_block() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class AppCustomer {
    public function getName(): string { return ''; }
}
class MollieCustomer {
    public function createPayment(string $data): MolliePayment { return new MolliePayment(); }
}
class MolliePayment {
    public function getCheckoutUrl(): string { return ''; }
}
class MollieClient {
    public function getOrCreateCustomer(AppCustomer $c): MollieCustomer { return new MollieCustomer(); }
}
class Gateway {
    public function charge(AppCustomer $customer): void {
        $client = new MollieClient();
        try {
            $customer = $client->getOrCreateCustomer($customer);
            $molliePayment = $customer->createPayment('data');
            $url = $molliePayment->getCheckoutUrl();
        } catch (\Exception $e) {
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for reassigned variable inside try block, got: {:?}",
        diags
    );
}

/// The flip side: after reassignment inside a try block, members from
/// the OLD type that don't exist on the NEW type should be flagged.
#[test]
fn flags_unknown_member_after_reassignment_inside_try_block() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class OriginalType {
    public function onlyOnOriginal(): void {}
}
class ReplacementType {
    public function onlyOnReplacement(): void {}
}
class Service {
    public function process(OriginalType $var): void {
        try {
            $var = new ReplacementType();
            $var->onlyOnOriginal();
        } catch (\Exception $e) {
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("onlyOnOriginal")
                && message_text(&d.message).contains("ReplacementType")),
        "expected diagnostic for onlyOnOriginal() on ReplacementType after reassignment in try, got: {:?}",
        diags
    );
}

/// After the try/catch block, the variable could be either the original
/// type (if the try threw before the reassignment) or the new type.
/// Both types' members should be accepted.
#[test]
fn try_block_reassignment_is_conditional_after_try() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class TypeA {
    public function methodA(): void {}
}
class TypeB {
    public function methodB(): void {}
}
class Svc {
    public function run(TypeA $var): void {
        try {
            $var = new TypeB();
        } catch (\Exception $e) {
        }
        $var->methodA();
        $var->methodB();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "after try/catch, both original and reassigned types should be accepted, got: {:?}",
        diags
    );
}

/// Variable reassignment inside a `catch` block should also be tracked.
#[test]
fn catch_block_variable_reassignment_tracked() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class ErrorResult {
    public function getErrorCode(): int { return 0; }
}
class SuccessResult {
    public function getData(): string { return ''; }
}
class Handler {
    public function handle(): void {
        $result = new SuccessResult();
        try {
            $result->getData();
        } catch (\Exception $e) {
            $result = new ErrorResult();
            $result->getErrorCode();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for reassigned variable inside catch block, got: {:?}",
        diags
    );
}

/// When a class extends `Collection<int, T>` via `@extends`, accessing
/// `$this->items` should yield `array<int, T>` with the generic
/// substitution applied, so that iterating it and calling a
/// generics-aware helper both resolve the element type.
#[test]
fn no_diagnostic_for_this_items_on_generic_collection_subclass() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
/**
 * @template TKey
 * @template TValue
 */
class Collection {
    /** @var array<TKey, TValue> */
    public array $items = [];

    /** @return TValue|null */
    public function first(): mixed { return null; }
}

class PurchaseFileProduct {
    public int $order_amount = 0;
    public string $name = '';
}

/**
 * @template TKey
 * @template TValue
 * @param array<TKey, TValue> $array
 * @param callable(TValue, TKey): bool $callback
 * @return bool
 */
function array_any(array $array, callable $callback): bool { return false; }

/**
 * @extends Collection<int, PurchaseFileProduct>
 */
final class PurchaseFileProductCollection extends Collection {
    public function hasIssues(): bool {
        return array_any($this->items, fn($item) => $item->order_amount > 0);
    }

    public function hasName(): bool {
        return array_any($this->items, fn($item) => $item->name !== '');
    }

    public function foreachWorks(): void {
        foreach ($this->items as $item) {
            $item->order_amount;
            $item->name;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for $this->items on generic Collection subclass, got: {:?}",
        diags
    );
}

/// When a variable is assigned before a foreach, then reassigned inside
/// a try block nested inside the foreach body, the type should still
/// resolve for accesses after the reassignment (still inside the try).
#[test]
fn no_false_positive_when_variable_reassigned_inside_try_inside_foreach() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Decimal {
    public function sub(string $v): self { return new self(); }
    public function isZero(): bool { return true; }
    public function isNegative(): bool { return true; }
    public function isPositive(): bool { return true; }
    public function toFixed(int $places): string { return ''; }
}

/**
 * @property Decimal $amount
 * @property string $state
 */
class Payment {
}

/**
 * @property Decimal $amount
 */
class Order {
}

class CaptureException extends \Exception {}
class InvalidStateException extends \Exception {}
class CaptureService {
    public function captureReservedPayment(Payment $p, Decimal $amount): void {}
}

class OrderService {
    /** @param list<Payment> $payments */
    public function capture(Order $order, array $payments): void {
        $remaining = $order->amount;
        foreach ($payments as $payment) {
            if ($payment->state === 'paid') {
                $remaining = $remaining->sub('1');
            }
        }

        $svc = new CaptureService();
        foreach ($payments as $payment) {
            if ($payment->state !== 'reserved') {
                continue;
            }

            $toCapture = $remaining->isPositive() ? $payment->amount : $remaining;
            if ($toCapture->isZero() || $toCapture->isNegative()) {
                break;
            }

            try {
                $svc->captureReservedPayment($payment, $toCapture);
                $remaining = $remaining->sub('1');
            } catch (CaptureException|InvalidStateException $e) {
            }
        }

        if ($remaining->isPositive() && !$remaining->isZero()) {
            throw new \RuntimeException('remaining: ' . $remaining->toFixed(2));
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for variable reassigned inside try-inside-foreach, got: {:?}",
        diags
    );
}

/// Regression test for self-referential variable reassignment: when a
/// variable is reassigned inside a *nested* foreach via
/// `$result = $result->add(...)`, the forward walker must resolve the
/// outer foreach access correctly without a false "type could not be
/// resolved" diagnostic.
#[test]
fn no_false_positive_when_variable_reassigned_inside_nested_foreach() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Decimal {
    public function add(string $v): self { return new self(); }
    public function mul(string $v): self { return new self(); }
}

class Item {
    public Decimal $cost;
    public function isBundle(): bool { return false; }
    /** @return list<Item> */
    public function getChildren(): array { return []; }
}

class OrderService {
    /** @param list<Item> $items */
    public function calculateCost(array $items): Decimal {
        $zero = new Decimal();
        $result = $zero;
        foreach ($items as $item) {
            if ($item->isBundle()) {
                $children = $item->getChildren();
                foreach ($children as $child) {
                    $result = $result->add($child->cost->mul('1'));
                }

                continue;
            }

            $result = $result->add($item->cost->mul('1'));
        }

        return $result->mul('1');
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for variable reassigned inside nested foreach loops, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// `object` return/parameter type and `is_object()` guard clauses
// ═══════════════════════════════════════════════════════════════════════════

/// A call whose return type is `object` is the "any object" escape
/// hatch: property/method access on the result is always valid at
/// runtime, so no unresolved-member diagnostic should fire.
#[test]
fn no_diagnostic_for_object_return_type_member_access() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Repo {
    public function all(): object { return new \stdClass(); }
}
function test(Repo $r): void {
    $x = $r->all()->projects ?? [];
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for member access on object return type, got: {:?}",
        diags
    );
}

/// Adding nullability (`?object`) must not lose the `object` type and
/// leave the subject unresolvable.
#[test]
fn no_diagnostic_for_nullable_object_return_type_member_access() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Repo {
    public function all(): ?object { return new \stdClass(); }
}
function test(Repo $r): void {
    $x = $r->all()->projects ?? [];
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for member access on nullable object return type, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_after_is_object_guard() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
function test(mixed $data): void {
    if (is_object($data)) {
        echo $data->error_link;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after is_object() guard, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_after_is_object_guard_on_real_union() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Thing {
    public function bar(): void {}
}
function test(string|Thing $file): void {
    if (is_object($file)) {
        $file->bar();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after is_object() guard on a real union, got: {:?}",
        diags
    );
}

/// A parameter declared `string` is never an object, so the body of an
/// `is_object()` guard on it cannot run and the parameter holds `never`
/// there, the way it does inside any other check it cannot pass.
#[test]
fn is_object_guard_on_declared_string_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(string $file): void {
    if (is_object($file)) {
        $file->getPathname();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert_eq!(scalar_diags.len(), 1, "got: {scalar_diags:?}");
    assert!(
        message_text(&scalar_diags[0].message).contains("on never"),
        "got: {:?}",
        scalar_diags[0].message
    );
}

/// A type only a docblock declares is not enforced, so an `instanceof`
/// check that contradicts it guards against a value the docblock got
/// wrong.  The branch runs on the checked class, not on `never`.
#[test]
fn instanceof_contradicting_docblock_only_param_narrows_to_checked_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class DbExpr {
    public function render(): string { return ''; }
}
/** @param string $identifier */
function quote($identifier): string {
    if ($identifier instanceof DbExpr) {
        return $identifier->render();
    }
    return $identifier;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A `@return` tag is not enforced either, whether the call is of a
/// function or a method, and however its value reaches the variable.
#[test]
fn instanceof_contradicting_docblock_return_narrows_to_checked_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @return string */
function load() { return ''; }
class Loader {
    /** @return string */
    public function load($key) { return ''; }
    /** @return string */
    public static function make() { return ''; }
}
function test(Loader $loader, bool $flag): void {
    $a = load();
    if ($a instanceof DbExpr) { $a->render(); }
    $b = $loader->load('x');
    if ($b instanceof DbExpr) { $b->render(); }
    $c = Loader::make();
    if ($c instanceof DbExpr) { $c->render(); }
    $d = $flag ? load() : 'x';
    if ($d instanceof DbExpr) { $d->render(); }
    $e = $a;
    if ($e instanceof DbExpr) { $e->render(); }
    if (($f = load()) instanceof DbExpr) { $f->render(); }
    if ($loader->load('y') instanceof DbExpr) { $loader->load('y')->render(); }
    $g = load();
    echo $g instanceof DbExpr ? $g->render() : $g;
    $h = load();
    $run = function () use ($h) {
        if ($h instanceof DbExpr) { $h->render(); }
    };
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A native return type is enforced, whatever the docblock adds to it.
#[test]
fn instanceof_contradicting_native_return_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @return non-empty-string */
function load(): string { return 'a'; }
function test(): void {
    $a = load();
    if ($a instanceof DbExpr) { $a->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

/// A property with only a `@var` tag holds whatever was written to it.
#[test]
fn instanceof_contradicting_docblock_property_narrows_to_checked_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
class Holder {
    /** @var string */
    public $d;
    /** @var string */
    public static $s;
    public function test(Holder $other): void {
        if ($this->d instanceof DbExpr) { $this->d->render(); }
        if ($other->d instanceof DbExpr) { $other->d->render(); }
        if (self::$s instanceof DbExpr) { self::$s->render(); }
        $value = $this->d;
        if ($value instanceof DbExpr) { $value->render(); }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// PHP checks a typed property on every write.
#[test]
fn instanceof_contradicting_native_property_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
class Holder {
    /** @var non-empty-string */
    public string $d = 'a';
    public function test(): void {
        if ($this->d instanceof DbExpr) { $this->d->render(); }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

/// A native `array` says nothing about its entries, however they are read.
#[test]
fn instanceof_contradicting_docblock_array_entry_narrows_to_checked_class() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
class Holder {
    /** @var array<string, string> */
    public array $map = [];
    /** @param array{a: string, b: string} $c */
    public function test(array $c): void {
        if ($c['a'] instanceof DbExpr) { $c['a']->render(); }
        $entry = $c['b'];
        if ($entry instanceof DbExpr) { $entry->render(); }
        if ($this->map['k'] instanceof DbExpr) { $this->map['k']->render(); }
        ['a' => $taken] = $c;
        if ($taken instanceof DbExpr) { $taken->render(); }
        $first = reset($c);
        if ($first instanceof DbExpr) { $first->render(); }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// Sorting an array or taking an entry off it makes the entries left no
/// more certain than the docblock that declares them.
#[test]
fn instanceof_contradicting_docblock_entry_of_rearranged_array_narrows() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
/** @param list<string> $c */
function test(array $c): void {
    sort($c);
    $first = array_shift($c);
    if ($first instanceof DbExpr) { $first->render(); }
    if ($c[0] instanceof DbExpr) { $c[0]->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A call that asserts a class is a check like any other: it wins over a
/// docblock, and proves the code after it dead against a native type.
#[test]
fn asserting_call_contradicting_docblock_narrows_to_asserted_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class Check {
    /**
     * @template T of object
     * @param class-string<T> $expected
     * @phpstan-assert =T $actual
     */
    public static function isA(string $expected, mixed $actual): void {}
}
/** @return string[] */
function rates() { return []; }
function documented(): void {
    $rates = rates();
    Check::isA(DbExpr::class, $rates[0]);
    $rates[0]->render();
}
function native(string $rate): void {
    Check::isA(DbExpr::class, $rate);
    $rate->render();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [22], "got: {diags:?}");
}

/// A `@var` tag for another variable leaves the property write below it in
/// place.
#[test]
fn var_docblock_for_the_written_value_keeps_the_property_write() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Entity {
    public function save(): void {}
}
class Link {
    /** @var Entity */
    protected $entity;
    public function load(object $loaded): void {
        if (empty($this->entity)) {
            /** @var Entity $loaded */
            $this->entity = $loaded;
            $this->entity->save();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// An entry the code itself wrote is known, not documented.
#[test]
fn instanceof_contradicting_written_array_entry_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
function test(): void {
    $c = ['a' => 'x'];
    $entry = $c['a'];
    if ($entry instanceof DbExpr) { $entry->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

/// A type guard finds a docblock wrong the way an `instanceof` does.
#[test]
fn type_guard_contradicting_docblock_param_narrows_to_guarded_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @param string $s */
function test($s): void {
    if (is_object($s)) {
        $s->render();
        if ($s instanceof DbExpr) { $s->render(); }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A native type rules the guard out.
#[test]
fn type_guard_contradicting_native_param_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @param non-empty-string $s */
function test(string $s): void {
    if (is_object($s)) {
        $s->render();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

/// What a callee leaves in a by-reference argument is not checked against
/// its parameter's type, native or not.
#[test]
fn instanceof_after_by_reference_call_narrows_to_checked_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @param string $v */
function fill(&$v): void {}
function store(string &$v): void {}
/** @param string $x */
function test(&$x): void {
    fill($x);
    if ($x instanceof DbExpr) { $x->render(); }
    $y = 'a';
    store($y);
    if ($y instanceof DbExpr) { $y->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// Each half of a `||` contradicts the docblock on its own, so the branch
/// runs on whichever class was found.
#[test]
fn either_instanceof_contradicting_docblock_param_narrows_to_checked_classes() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @param string $s */
function test($s): void {
    if ($s instanceof DbExpr || $s instanceof DbRaw) { $s->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// The call decides a conditional return type, so a check of the outcome it
/// ruled out is dead.
#[test]
fn instanceof_contradicting_conditional_return_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
class DbRaw {
    public function render(): string { return ''; }
}
/** @return ($raw is true ? DbExpr : string) */
function load(bool $raw) { return ''; }
function test(): void {
    $r = load(false);
    if ($r instanceof DbExpr) { $r->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

/// A truthiness or `null` check finds a docblock that allows only `null` or
/// `false` wrong, and leaves what PHP allows.
#[test]
fn truthy_check_contradicting_docblock_null_leaves_the_value() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Block {
    public function getItems(): array { return []; }
}
/** @return null */
function typed(): ?Block { return new Block(); }
class Tree {
    /** @var null */
    public $child;
    /** @return null */
    public function getChild() { return null; }
    /** @return false */
    public function find() { return false; }
    /** @param array{a: null} $row */
    public function test(array $row, bool $flag): void {
        $a = $this->getChild();
        if ($a) { $a->getItems(); }
        $b = $this->getChild();
        if ($b !== null) { $b->getItems(); }
        $c = $this->getChild();
        if (!$c) { return; }
        $c->getItems();
        $d = $this->getChild();
        if (!empty($d)) { $d->getItems(); }
        $e = $this->getChild();
        if (!is_null($e)) { $e->getItems(); }
        $f = $this->getChild();
        if (isset($f)) { $f->getItems(); }
        $g = $this->find();
        if ($g) { $g->getItems(); }
        $h = $this->find();
        if ($h !== false) { $h->getItems(); }
        $i = $this->getChild();
        if ($i != null) { $i->getItems(); }
        $j = $this->getChild();
        if ($j && $j->getItems()) { $j->getItems(); }
        $k = $this->getChild();
        if ($flag && $k) { $k->getItems(); }
        if ($this->child) { $this->child->getItems(); }
        if ($row['a']) { $row['a']->getItems(); }
        $l = $this->getChild();
        echo $l ? $l->getItems() : '';
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// What PHP does enforce still types the value the check finds.
#[test]
fn truthy_check_contradicting_docblock_null_leaves_the_native_type() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Block {
    public function getItems(): array { return []; }
}
/** @return null */
function typed(): ?Block { return new Block(); }
/** @return null */
function nothing(): null { return null; }
function test(): void {
    $a = typed();
    if ($a) {
        $a->getItems();
        $a->missing();
    }
    $b = nothing();
    if ($b) { $b->getItems(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let found: Vec<(u32, &str)> = diags
        .iter()
        .map(|d| (d.range.start.line, message_text(&d.message)))
        .collect();
    assert_eq!(found.len(), 2, "got: {found:?}");
    assert_eq!(found[0].0, 13, "got: {found:?}");
    assert!(found[0].1.contains("Block"), "got: {found:?}");
    assert_eq!(found[1].0, 16, "got: {found:?}");
    assert!(found[1].1.contains("on never"), "got: {found:?}");
}

/// Two checks no value passes both of prove the path dead whatever the
/// docblock says.
#[test]
fn checks_that_contradict_each_other_leave_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Block {
    public function getItems(): array { return []; }
}
class Tree {
    /** @return Block|null */
    public function getChild() { return null; }
    /** @return Block|false */
    public function find() { return false; }
    public function test(): void {
        $a = $this->getChild();
        if ($a === null) {
            if ($a) { $a->getItems(); }
        }
        $b = $this->getChild();
        if (!$b) {
            if ($b) { $b->getItems(); }
        }
        $c = $this->getChild();
        if (is_null($c)) {
            if ($c !== null) { $c->getItems(); }
        }
        $d = $this->find();
        if ($d === false) {
            if ($d) { $d->getItems(); }
        }
        $e = $this->getChild();
        if (!isset($e)) {
            if ($e) { $e->getItems(); }
        }
        $f = $this->getChild();
        if ($f == null) {
            if ($f) { $f->getItems(); }
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [13, 17, 21, 25, 29, 33], "got: {diags:?}");
    assert!(
        diags
            .iter()
            .all(|d| message_text(&d.message).contains("on never")),
        "got: {diags:?}"
    );
}

/// The path that skips a check the docblock says always holds says nothing
/// about the value, so it does not erase what the check's branch wrote.
#[test]
fn filling_a_value_documented_as_null_leaves_what_was_written() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Block {}
class Tree {
    /** @var null */
    private $child;
    /** @return null */
    public function getChild() { return null; }
    /** @param array{a: null} $row */
    public function test(array $row): void {
        $a = $this->getChild();
        if ($a === null) { $a = new Block(); }
        $a->missing();
        $b = $this->getChild();
        if (!$b) { $b = new Block(); }
        $b->missing();
        if ($this->child === null) { $this->child = new Block(); }
        $this->child->missing();
        if ($row['a'] === null) { $row['a'] = new Block(); }
        $row['a']->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [12, 15, 17, 19], "got: {diags:?}");
    assert!(
        diags
            .iter()
            .all(|d| message_text(&d.message).contains("Block")),
        "got: {diags:?}"
    );
}

/// A proof read back below a join (`hasStatus()` was falsy wherever `$e` is
/// still a `Denied`) rules a second check of it out as the check itself did.
#[test]
fn a_falsy_result_read_back_after_a_join_still_rules_a_check_out() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Failure {
    public function code(): int { return 1; }
}
class Denied extends Failure {
    /** @return bool */
    public function hasStatus() { return true; }
}
interface Request {}
function test(Failure $e): void {
    if ($e instanceof Denied && $e->hasStatus()) { return; }
    if ($e instanceof Denied && !$e->hasStatus()) { return; }
    if ($e instanceof Request) { $e->code(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// The paths of a branch join what PHP guarantees, so a check below the
/// join sees every value either path let through.
#[test]
fn checks_after_a_join_see_what_either_path_allowed() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class DbExpr {
    public function render(): string { return ''; }
}
/** @param string $s */
function test($s): void {
    if ($s) { echo 'set'; } else { echo 'empty'; }
    if ($s instanceof DbExpr) { $s->render(); }
    if ($s) {
        if ($s instanceof DbExpr) { $s->render(); }
        if (is_object($s)) { $s->render(); }
    }
}
/** @return null */
function none() { return null; }
function loop(): void {
    $x = none();
    foreach ([1, 2] as $i) {
        if ($x === null) { continue; }
        $x->render();
    }
    if ($x) { $x->render(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// The same check against a native `string` cannot pass, so the branch is
/// dead and the parameter is `never` there.
#[test]
fn instanceof_contradicting_native_param_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class DbExpr {
    public function render(): string { return ''; }
}
/** @param string $identifier */
function quote(string $identifier): string {
    if ($identifier instanceof DbExpr) {
        return $identifier->render();
    }
    return $identifier;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

/// A member reached through `@mixin` keeps its own return type even when
/// that type names no class (here a template the interface leaves
/// unbound), rather than taking the mixin's `__call` return type.  Taking
/// it made the value the interface, which a `final` class can't be, so the
/// guard below left `never`.
#[test]
fn mixin_member_returning_an_unbound_template_ignores_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Model {}
final class Review extends Model { public int $id = 0; }
/** @template TModel of Model */
class Builder {
    /** @return TModel|null */
    public function first() { return null; }
    /** @return static */
    public function __call(string $method, array $parameters) { return $this; }
}
/** @mixin Builder */
interface BuilderContract {}
function find(BuilderContract $query): int {
    $review = $query->first();
    if (!$review instanceof Review) {
        return 0;
    }
    return $review->id;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A negated check that contradicts the docblock-declared element type of
/// an iterated array leaves the value as it was rather than ruling every
/// alternative out.
#[test]
fn negated_instanceof_on_docblock_element_type_leaves_value_unnarrowed() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface HeaderParameter {
    public function getName(): string;
}
/** @param HeaderParameter[] $parameters */
function check(array $parameters): void {
    foreach ($parameters as $parameter) {
        if (!$parameter instanceof HeaderParameter) {
            throw new \InvalidArgumentException($parameter->getName());
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// An inline `@var` tag is no more enforced than a `@param` one.
#[test]
fn negated_instanceof_on_var_tag_leaves_value_unnarrowed() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Block {
    public function getName(): string;
}
function check(object $registry): void {
    /** @var Block $block */
    $block = $registry->get();
    if (!$block instanceof Block) {
        throw new \InvalidArgumentException($block->getName());
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A negated check that the parameter's native type already guarantees
/// still rules every alternative out.
#[test]
fn negated_instanceof_on_native_param_leaves_never() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface HeaderParameter {
    public function getName(): string;
}
function check(HeaderParameter $parameter): void {
    if (!$parameter instanceof HeaderParameter) {
        throw new \InvalidArgumentException($parameter->getName());
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("on never"),
        "got: {:?}",
        diags[0].message
    );
}

#[test]
fn no_diagnostic_for_empty_on_missing_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public string $name = '';
}

function test(Item $item): void {
    if (empty($item->maybeDynamic)) {
        echo 'ok';
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "empty() should suppress unknown-property diagnostics, got: {:?}",
        diags
    );
}

#[test]
fn no_scalar_member_access_for_isset_on_union_with_stdclass() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public string $name = '';
}

function test(Item|\stdClass $item): void {
    if (isset($item->maybeDynamic)) {
        echo 'ok';
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "isset() on a union with stdClass should not flag the other union members, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_after_is_object_guard_with_negated_early_return() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
function test(mixed $data): void {
    if (!is_object($data)) {
        return;
    }
    echo $data->error_link;
    echo $data->something_else;
    $data->doStuff();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after negated is_object() early return, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_after_is_object_in_compound_and_condition() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
function test(mixed $data): void {
    if (is_object($data) && property_exists($data, 'error_link') && is_string($data->error_link)) {
        echo stripslashes($data->error_link);
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after is_object() in compound && condition, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_object_typed_parameter() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
function test(object $data): void {
    echo $data->name;
    $data->doStuff();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for object-typed parameter, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// class-string<T> static return type resolution / in_array guards
// ═══════════════════════════════════════════════════════════════════════════

/// When a parameter is typed `class-string<BackedEnum>` and we call
/// `$class::cases()`, the `static[]` return type should resolve to
/// `BackedEnum[]`, making foreach items typed as `BackedEnum` with
/// `->name` and `->value` available.
#[test]
fn no_diagnostic_for_class_string_static_return_in_foreach() {
    let backend = create_test_backend_with_stubs();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class OptionList {
    /**
     * @param class-string<BackedEnum> $class
     */
    public static function enum(BackedEnum $value, string $class, array $exclude = [], string $method = ''): void {
        foreach ($class::cases() as $item) {
            if (in_array($item, $exclude, true)) {
                continue;
            }

            $name = $method ? $item->{$method}() : $item->name;

            $val = $item->value;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for class-string<BackedEnum> foreach item members, got: {:?}",
        diags
    );
}

/// `$class::from('foo')` returns `static` which should resolve to
/// `BackedEnum` when `$class` is `class-string<BackedEnum>`.
#[test]
fn no_diagnostic_for_class_string_static_return_chained() {
    let backend = create_test_backend_with_stubs();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Svc {
    /**
     * @param class-string<BackedEnum> $class
     */
    public function resolve(string $class): void {
        $result = $class::from('foo');
        $name = $result->name;
        $val  = $result->value;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for class-string<BackedEnum> static return chain, got: {:?}",
        diags
    );
}

/// When `in_array($item, $exclude, true)` is used as a guard clause
/// (`if (...) { continue; }`), the narrowing must NOT exclude the
/// variable's type when the haystack's element type matches the
/// variable's type — the check filters by value, not by type.
#[test]
fn in_array_guard_does_not_wipe_type_when_element_matches() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public string $name;
}

class Svc {
    /**
     * @param array<int, Foo> $exclude
     */
    public function run(Foo $item, array $exclude): void {
        if (in_array($item, $exclude, true)) {
            return;
        }
        $name = $item->name;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "in_array guard should not wipe variable type when element type matches, got: {:?}",
        diags
    );
}

/// When the variable is a union type and the haystack element type is
/// one of the union members, the guard clause does not rule that member
/// out: a `Foo` the list does not hold gets past it.
#[test]
fn in_array_guard_keeps_the_element_class_in_a_union() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Foo {
    public string $fooName;
}
class Bar {
    public string $barName;
}

class Svc {
    /**
     * @param Foo|Bar $item
     * @param array<int, Foo> $fooList
     */
    public function run(object $item, array $fooList): void {
        if (in_array($item, $fooList, true)) {
            return;
        }
        $name = $item->fooName;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "in_array guard should not rule out Foo, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Unresolvable instanceof target
// ═══════════════════════════════════════════════════════════════════════════

/// Assert that a member read through a subject narrowed to a class that
/// cannot be loaded gets the "cannot verify" warning an unloadable class
/// always gets, and never a claim that the member does not exist on the
/// type the subject had before the check.
fn assert_only_unverifiable(diags: &[Diagnostic], form: &str) {
    assert!(
        !diags.is_empty()
            && diags.iter().all(|d| message_text(&d.message)
                == "Cannot check method getTypes(), because type UnionType could not be resolved"),
        "expected only the unresolved-class warning ({form}), got: {diags:?}"
    );
}

/// When the instanceof target class cannot be resolved (e.g. it lives in
/// a phar), the ternary then-branch holds that class rather than the
/// subject's declared type, so a member only the subclass declares is
/// not reported missing.
#[test]
fn instanceof_target_unresolvable_ternary_reports_only_the_unresolved_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Type {
    public function describe(): string;
}

class Test {
    /** @param Type $argType */
    public function run(Type $argType): void {
        $types = $argType instanceof UnionType ? $argType->getTypes() : [$argType];
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_only_unverifiable(&diags, "ternary");
}

/// Same scenario but with an if-body instead of a ternary.
#[test]
fn instanceof_target_unresolvable_if_body_reports_only_the_unresolved_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Type {
    public function describe(): string;
}

class Test {
    public function run(Type $argType): void {
        if ($argType instanceof UnionType) {
            $argType->getTypes();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_only_unverifiable(&diags, "if-body");
}

/// Same scenario but with `assert($var instanceof ...)`.
#[test]
fn instanceof_target_unresolvable_assert_reports_only_the_unresolved_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Type {
    public function describe(): string;
}

class Test {
    public function run(Type $argType): void {
        assert($argType instanceof UnionType);
        $argType->getTypes();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_only_unverifiable(&diags, "assert");
}

/// Same scenario but with inline `&&` narrowing.
#[test]
fn instanceof_target_unresolvable_and_chain_reports_only_the_unresolved_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Type {
    public function describe(): string;
}

function test(Type $t): void {
    $t instanceof UnionType && $t->getTypes();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_only_unverifiable(&diags, "&& chain");
}

// ═══════════════════════════════════════════════════════════════════════════
// Regression: variable from a nullsafe method chain must still resolve
// ═══════════════════════════════════════════════════════════════════════════

/// A variable assigned from a method call chain must resolve correctly
/// for diagnostics.  This catches regressions where the diagnostic
/// outcome path diverges from completion/hover and incorrectly reports
/// the variable as untyped.
#[test]
fn no_unresolved_for_variable_assigned_from_method_chain() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class DebtCollection {
    public function isResolved(): bool { return false; }
}

class Order {
    public function getDebtCollection(): ?DebtCollection { return null; }
}

class Period {
    public function getOrder(): ?Order { return null; }
}

class Test {
    public function run(Period $period): void {
        $debt = $period->getOrder()?->getDebtCollection();
        if ($debt) {
            $debt->isResolved();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for variable assigned from method chain, got: {:?}",
        diags
    );
}

/// `$results[$i]->activities[$id]->extras` where `$results` is
/// `array<int, WeeklyResultDto>` and the property chain walks through
/// typed properties with array access in between.
#[test]
fn no_diagnostic_for_interleaved_array_access_property_chain() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class ExtraPointsDto {
    public string $label;
}

class ActivityResultDto {
    /** @var list<ExtraPointsDto> */
    public array $extras = [];
    public int $activityId;
}

class WeeklyResultDto {
    /** @var array<int, ActivityResultDto> */
    public array $activities;
    public int $week;
}

function test(): void {
    /** @var array<int, WeeklyResultDto> */
    $results = [];

    $results[0]->activities[1]->extras[] = new ExtraPointsDto();
    $results[0]->activities[1]->activityId;
    $results[0]->week;
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for interleaved array-access property chain, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Property narrowing via guard clauses (property subject, not variable)
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_false_positive_after_negated_instanceof_guard_on_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Dog {
    public function bark(): string { return ''; }
}
class Cat {
    public function purr(): string { return ''; }
}
class Svc {
    private Dog|Cat $pet;
    public function test(): void {
        if ($this->pet instanceof Dog) {
            $this->pet->bark();
        }
        if (!$this->pet instanceof Cat) {
            return;
        }
        $this->pet->purr();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after negated instanceof guard on property, got: {:?}",
        diags
    );
}

#[test]
fn no_false_positive_after_positive_instanceof_guard_on_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Dog {
    public function bark(): string { return ''; }
}
class Cat {
    public function purr(): string { return ''; }
}
class Svc {
    private Dog|Cat $pet;
    public function test(): void {
        if ($this->pet instanceof Cat) {
            return;
        }
        $this->pet->bark();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after positive instanceof guard excludes Cat on property, got: {:?}",
        diags
    );
}

#[test]
fn no_false_positive_after_assert_instanceof_on_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Dog {
    public function bark(): string { return ''; }
}
class Cat {
    public function purr(): string { return ''; }
}
class Svc {
    /** @var Dog|Cat|null */
    public $pet;
    public function test(): void {
        assert($this->pet instanceof Dog);
        $this->pet->bark();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after assert instanceof on property, got: {:?}",
        diags
    );
}

/// When a method has a conditional return type like
/// `($type is class-string<SomeInterface> ? ThenType : ElseType)`, and
/// the argument class does NOT implement `SomeInterface`, the analyser
/// should use the else-branch return type.
#[test]
fn no_false_positive_conditional_return_class_string_bound() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface FormInterface {
    public function submit(mixed $data): void;
    public function getData(): mixed;
}
interface FormFlowTypeInterface {}
interface FormFlowInterface {}
abstract class AbstractController {
    /**
     * @return ($type is class-string<FormFlowTypeInterface> ? FormFlowInterface : FormInterface)
     */
    protected function createForm(string $type, mixed $data = null, array $options = []): FormInterface {}
}
class ImageUploadFormType {}
class ImageController extends AbstractController {
    public function store(): void {
        $form = $this->createForm(ImageUploadFormType::class);
        $form->submit([]);
        $form->getData();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let unknown_diags: Vec<_> = diags
        .iter()
        .filter(|d| {
            d.code == Some(Code::String("unknown_member".to_string()))
                || d.code == Some(Code::String("scalar_member_access".to_string()))
        })
        .collect();
    assert!(
        unknown_diags.is_empty(),
        "should not flag unknown members on $form when createForm conditional returns FormInterface, got: {:?}",
        unknown_diags
    );
}

/// Cross-file variant: the base class with the conditional return type
/// is in a separate file (simulating a vendor package).  This exercises
/// `conditional_return` being inherited through `resolve_class_fully`
/// when the method is defined in an ancestor loaded via the class
/// loader.
#[test]
fn no_false_positive_conditional_return_class_string_bound_cross_file() {
    let backend = create_test_backend();
    let base_php = r#"<?php
interface FormInterface {
    public function submit(mixed $data): void;
    public function getData(): mixed;
}
interface FormFlowTypeInterface {}
interface FormFlowInterface {}
abstract class AbstractController {
    /**
     * @return ($type is class-string<FormFlowTypeInterface> ? FormFlowInterface : FormInterface)
     */
    protected function createForm(string $type, mixed $data = null, array $options = []): FormInterface {}
}
"#;
    let controller_php = r#"<?php
class ImageUploadFormType {}
class ImageController extends AbstractController {
    public function store(): void {
        $form = $this->createForm(ImageUploadFormType::class);
        $form->submit([]);
        $form->getData();
    }
}
"#;
    // Index the base file first (simulates vendor classes).
    backend.update_ast("file:///base.php", base_php);
    // Then index the controller file.
    backend.update_ast("file:///controller.php", controller_php);

    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(
        "file:///controller.php",
        controller_php,
        &mut diags,
    );
    let unknown_diags: Vec<_> = diags
        .iter()
        .filter(|d| {
            d.code == Some(Code::String("unknown_member".to_string()))
                || d.code == Some(Code::String("scalar_member_access".to_string()))
        })
        .collect();
    assert!(
        unknown_diags.is_empty(),
        "cross-file: should not flag unknown members on $form when createForm conditional returns FormInterface, got: {:?}",
        unknown_diags
    );
}

/// When two `array_map` calls in the same method use different closure
/// parameter names that happen to collide (e.g. `$row`), the second
/// closure's parameter type must come from its own type hint, not from
/// the first closure's `@param` docblock.
#[test]
fn no_false_positive_closure_param_scope_leak_between_array_maps() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Activity {
    public int $id = 0;
    public function toResponseObject(): string { return ''; }
}
class Repo {
    /**
     * @return list<array{activity: int, distance: int}>
     */
    public function getStats(): array { return []; }

    /**
     * @return list<Activity>
     */
    public function getActivities(): array { return []; }

    public function run(): void {
        $rows = $this->getStats();

        $ids = \array_map(
            /** @param array{activity: int, distance: int} $row */
            static fn(array $row): int => $row['activity'],
            $rows,
        );

        /** @var list<Activity> */
        $activities = $this->getActivities();

        $result = \array_map(
            static fn(Activity $row): string => $row->toResponseObject(),
            $activities,
        );
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "should not flag scalar_member_access on $row->toResponseObject() in second closure, got: {:?}",
        scalar_diags
    );
    let unknown_diags: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("toResponseObject"))
        .collect();
    assert!(
        unknown_diags.is_empty(),
        "should not flag unknown member 'toResponseObject' on $row in second closure, got: {:?}",
        unknown_diags
    );
}

/// After `if (!$this->model instanceof Order) { return; }`,
/// `$this->model` is narrowed to `Order`.  A foreach over
/// `$this->model->items` should resolve the element type so that member
/// accesses on the loop variable don't fire.
#[test]
fn no_false_positive_foreach_over_narrowed_property_after_guard_clause() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Item {
    public function name(): string { return ''; }
}
class Order {
    /** @return Item[] */
    public function getItems(): array { return []; }
    /** @var Item[] */
    public array $items;
}
class Svc {
    private ?Order $model;
    public function test(): void {
        if (!$this->model instanceof Order) {
            return;
        }
        foreach ($this->model->items as $item) {
            $item->name();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics after guard clause narrowing on property in foreach, got: {:?}",
        diags
    );
}

#[test]
fn no_diagnostic_for_arbitrary_method_on_soap_client() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
function test(\SoapClient $client): void {
    $client->gettransactionlist(['foo' => 'bar']);
    $client->delete(123);
    $client->capture('abc');
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for arbitrary methods on SoapClient, got: {:?}",
        diags
    );
}

/// When a class extends `SoapClient`, it inherits `__call`, so any
/// method call on it (or on a value returned as `SoapClient`) is valid.
#[test]
fn no_diagnostic_for_arbitrary_method_on_soap_client_subclass() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class MyService extends \SoapClient {
    public function getConnection(): \SoapClient { return $this; }
}
function test(): void {
    $svc = new MyService('http://example.com?wsdl');
    $svc->getConnection()->customMethod();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no diagnostics for arbitrary methods on SoapClient subclass, got: {:?}",
        diags
    );
}

/// `$m->prop = null;` records the property as exactly `null`.  A
/// following not-null assertion (`@phpstan-assert !null`, e.g.
/// PHPUnit's `assertNotNull`) must strip that tracked `null` so the
/// subsequent member access is not flagged as scalar member access on
/// `null`.
#[test]
fn not_null_assert_strips_tracked_null_on_property() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Clock {
    public function toString(): string { return ''; }
}
class Model {
    public ?Clock $at = null;
    public function save(): void {}
}
class Helper {
    /** @phpstan-assert !null $actual */
    public static function assertNotNull(mixed $actual): void {}
}
class Demo {
    public function run(Model $m): void {
        $m->at = null;
        $m->save();
        Helper::assertNotNull($m->at);
        echo $m->at->toString();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let scalar_diags: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("scalar_member_access".to_string())))
        .collect();
    assert!(
        scalar_diags.is_empty(),
        "assertNotNull should strip the tracked null, got: {:?}",
        scalar_diags
    );
}

/// A `@var array{First, Second}` annotation on an assignment must let
/// integer-indexed access resolve each positional entry to its own
/// type, so member access on `$pair[0]` / `$pair[1]` verifies against
/// the right class instead of reporting the subject type as unresolved.
#[test]
fn positional_shape_var_annotation_resolves_int_index_element() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Label {
    public function labelOnly(): void {}
}
class Stmt {
    public function stmtOnly(): void {}
}
class Node {
    /** @return Node[] */
    public function getChildren(): array { return []; }
}
function test(Node $n): void {
    /** @var array{Label, Stmt} $pair */
    $pair = $n->getChildren();
    $pair[0]->labelOnly();
    $pair[1]->stmtOnly();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "positional shape entries should resolve to their own type, got: {:?}",
        diags
    );
}

/// The same positional-shape resolution must work for a multiline
/// `@var array{...}` block with a trailing comma, and each entry must
/// resolve to the correct class (so a method that only exists on the
/// wrong entry is still flagged).
#[test]
fn positional_shape_multiline_var_annotation_resolves_int_index_element() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let php = r#"<?php
class Label {
    public function labelOnly(): void {}
}
class Stmt {
    public function stmtOnly(): void {}
}
class Node {
    /** @return Node[] */
    public function getChildren(): array { return []; }
}
function test(Node $n): void {
    /**
     * @var array{
     *     Label,
     *     Stmt,
     * } $pair
     */
    $pair = $n->getChildren();
    $pair[0]->labelOnly();
    $pair[1]->stmtOnly();
}
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", php);
    assert!(
        diags.is_empty(),
        "multiline positional shape entries should resolve, got: {:?}",
        diags
    );

    // A method that only exists on the *other* entry must still be flagged,
    // proving each index resolves to its own distinct type.
    let php_wrong = php.replace("$pair[0]->labelOnly();", "$pair[0]->stmtOnly();");
    let diags_wrong = unknown_member_diagnostics(&backend, "file:///test2.php", &php_wrong);
    assert!(
        diags_wrong
            .iter()
            .any(|d| message_text(&d.message).contains("stmtOnly")
                && message_text(&d.message).contains("Label")),
        "calling Stmt's method on $pair[0] (a Label) should be flagged, got: {:?}",
        diags_wrong
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// self:: / static:: inside macro registration closures
// ═══════════════════════════════════════════════════════════════════════════

/// Inside a closure passed to a `macro()` registration (Laravel
/// `Macroable`, Carbon), the runtime binds the closure with the macro
/// target as its scope, so `self::` and `static::` refer to the target
/// class. Protected members like Carbon's `Mixin::this()` are therefore
/// accessible and must not be flagged.
#[tokio::test]
async fn self_and_static_in_macro_closure_resolve_to_macro_target() {
    let backend = create_test_backend();
    let text = concat!(
        "<?php\n",
        "class DateBase {\n",
        "    protected static function this(): static { return new static(); }\n",
        "    public function diffForHumans(): string { return ''; }\n",
        "    /**\n",
        "     * @param-closure-this static $macro\n",
        "     */\n",
        "    public static function macro(string $name, callable $macro): void {}\n",
        "}\n",
        "class Provider {\n",
        "    public function boot(): void {\n",
        "        DateBase::macro('diffFromYear', function (int $year): string {\n",
        "            return self::this()->diffForHumans()\n",
        "                . static::this()->diffForHumans();\n",
        "        });\n",
        "    }\n",
        "}\n",
    );

    let diags = unknown_member_diagnostics(&backend, "file:///test/macro_self.php", text);
    assert!(
        diags.is_empty(),
        "self::/static:: inside a macro closure should resolve to the macro target, got: {:?}",
        diags
    );
}

/// A variable assigned from `$this` inside a `@param-closure-this`
/// closure holds the bound object, so its members are the bound class's.
#[tokio::test]
async fn variable_read_from_param_closure_this_uses_bound_class() {
    let backend = create_test_backend();
    let text = concat!(
        "<?php\n",
        "class Target { public function aim(): void {} }\n",
        "class Reg {\n",
        "    /** @param-closure-this Target $cb */\n",
        "    public static function on(\\Closure $cb): void {}\n",
        "}\n",
        "class Service {\n",
        "    public function run(): void {\n",
        "        Reg::on(function () {\n",
        "            $t = $this;\n",
        "            $t->aim();\n",
        "        });\n",
        "        $this->aim();\n",
        "    }\n",
        "}\n",
    );

    let diags = unknown_member_diagnostics(&backend, "file:///test/closure_this_var.php", text);
    assert_eq!(
        diags.len(),
        1,
        "only the `$this->aim()` outside the closure should be flagged, got: {:?}",
        diags
    );
    assert_eq!(diags[0].range.start.line, 12, "got: {:?}", diags);
}

/// `self::` outside the macro closure still resolves to the lexically
/// enclosing class, so a method that only exists on the macro target is
/// flagged there.
#[tokio::test]
async fn self_outside_macro_closure_stays_lexical() {
    let backend = create_test_backend();
    let text = concat!(
        "<?php\n",
        "class DateBase {\n",
        "    protected static function this(): static { return new static(); }\n",
        "    /**\n",
        "     * @param-closure-this static $macro\n",
        "     */\n",
        "    public static function macro(string $name, callable $macro): void {}\n",
        "}\n",
        "class Provider {\n",
        "    public function boot(): void {\n",
        "        DateBase::macro('noop', function (): void {\n",
        "        });\n",
        "        self::this();\n",
        "    }\n",
        "}\n",
    );

    let diags = unknown_member_diagnostics(&backend, "file:///test/macro_self_leak.php", text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("this")
                && message_text(&d.message).contains("Provider")),
        "self::this() outside the closure should be flagged on Provider, got: {:?}",
        diags
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Unions over classes sharing a short name
// ═══════════════════════════════════════════════════════════════════════════

/// A union whose members share a short name in different namespaces
/// (`NsA\Thing|NsB\Thing`) must keep both receivers.  Deduplicating
/// candidate classes by short name collapsed the pair, so members declared
/// only on the second one were reported as missing.
#[tokio::test]
async fn union_of_same_short_name_classes_keeps_both_receivers() {
    let backend = create_test_backend();
    let text = concat!(
        "<?php\n",
        "namespace NsA {\n",
        "    class Thing { public function onlyNsA(): string { return ''; } }\n",
        "}\n",
        "namespace NsB {\n",
        "    class Thing { public function onlyNsB(): string { return ''; } }\n",
        "}\n",
        "namespace App {\n",
        "    class Maker {\n",
        "        /** @return \\NsA\\Thing|\\NsB\\Thing */\n",
        "        public function make() { return new \\NsA\\Thing(); }\n",
        "    }\n",
        "    class Consumer {\n",
        "        public function test(Maker $maker): void {\n",
        "            $maker->make()->onlyNsA();\n",
        "            $maker->make()->onlyNsB();\n",
        "        }\n",
        "    }\n",
        "}\n",
    );

    let uri = "file:///test/short_name_union.php";
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "both halves of NsA\\Thing|NsB\\Thing should resolve, got: {:?}",
        diags
    );

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "forward walker should also keep both union receivers, got: {:?}",
        diags
    );
}

/// The dedup still has to bite: a member that exists on *neither* half of a
/// same-short-name union is reported once, not once per receiver.
#[tokio::test]
async fn union_of_same_short_name_classes_still_flags_missing_members() {
    let backend = create_test_backend();
    let text = concat!(
        "<?php\n",
        "namespace NsA {\n",
        "    class Thing { public function onlyNsA(): string { return ''; } }\n",
        "}\n",
        "namespace NsB {\n",
        "    class Thing { public function onlyNsB(): string { return ''; } }\n",
        "}\n",
        "namespace App {\n",
        "    class Maker {\n",
        "        /** @return \\NsA\\Thing|\\NsB\\Thing */\n",
        "        public function make() { return new \\NsA\\Thing(); }\n",
        "    }\n",
        "    class Consumer {\n",
        "        public function test(Maker $maker): void {\n",
        "            $maker->make()->nowhere();\n",
        "        }\n",
        "    }\n",
        "}\n",
    );

    let diags =
        unknown_member_diagnostics(&backend, "file:///test/short_name_union_miss.php", text);
    assert_eq!(
        diags.len(),
        1,
        "a member missing from both halves should be flagged exactly once, got: {:?}",
        diags
    );
    assert!(
        message_text(&diags[0].message).contains("nowhere"),
        "expected the diagnostic to name 'nowhere', got: {:?}",
        diags
    );
}

/// A standalone `/** @var … */` block declares the variable for the rest
/// of the enclosing body.  A whole-line `//` comment between the block
/// and the first statement must not detach it, and a preceding sibling
/// `if` block must not hide it from a later use site.
///
/// Before the forward walker applied standalone `@var` blocks, `$model`
/// only resolved through a backward text scan whose brace bookkeeping
/// mistook the closing `}` of an earlier `if` for the end of a sibling
/// function body, dropping the annotation from that point on.
#[tokio::test]
async fn standalone_var_docblock_survives_line_comment_and_sibling_blocks() {
    let backend = create_test_backend();
    let text = concat!(
        "<?php\n",
        "class Model {\n",
        "    public ?string $rawImageUrl = null;\n",
        "    public int $ratingCount = 0;\n",
        "    public float $ratingScore = 0.0;\n",
        "}\n",
        "function render() {\n",
        "    /**\n",
        "     * @var Model $model\n",
        "     */\n",
        "\n",
        "// short\n",
        "$schema = [];\n",
        "\n",
        "if ($model->rawImageUrl !== null) {\n",
        "    $schema['image'] = $model->nope;\n",
        "}\n",
        "\n",
        "if ($model->ratingCount > 0) {\n",
        "    $schema['aggregateRating'] = [\n",
        "        'ratingValue' => $model->alsoNope,\n",
        "    ];\n",
        "}\n",
        "}\n",
    );

    let diags = unknown_member_diagnostics_with_scope_cache(
        &backend,
        "file:///test/standalone_var_docblock.php",
        text,
    );
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();

    // Both bogus members are flagged as *missing from Model*, which is
    // only possible when `$model` resolved to `Model` at both sites.
    assert!(
        messages.iter().any(|m| m.contains("nope")),
        "expected 'nope' to be flagged on Model, got: {:?}",
        messages
    );
    assert!(
        messages.iter().any(|m| m.contains("alsoNope")),
        "expected 'alsoNope' to be flagged on Model, got: {:?}",
        messages
    );
    assert!(
        !messages.iter().any(|m| m.contains("could not be resolved")),
        "$model must resolve at every use site, got: {:?}",
        messages
    );
}

#[test]
fn array_index_on_a_property_path_is_not_looked_up_as_a_member_name() {
    // A guard on `$obj->items[0]` seeds the forward walker's scope under the
    // key `$obj->items["0"]`.  That key's trailing segment is an array
    // access, so its type is the collection's element type.  Routing it down
    // the member path instead splits at the last `->` and looks up a member
    // literally named `items["0"]`, which a magic `__get` answers with
    // `mixed` — and the walker's scope is authoritative, so the bogus `mixed`
    // then defeats every later read of the same expression.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/Item.php",
                r#"<?php
namespace App;

class Item {
    public string $name;
}
"#,
            ),
            (
                "src/ItemCollection.php",
                r#"<?php
namespace App;

/**
 * @template TKey of array-key
 * @template TValue
 */
class ItemCollection implements \ArrayAccess {}
"#,
            ),
            (
                "src/Bag.php",
                r#"<?php
namespace App;

class Bag {
    /** @var ItemCollection<int, Item> */
    public ItemCollection $items;

    public function __get(string $name): mixed { return null; }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Bag;

class Service {
    /** @param Bag[] $bags */
    public function guarded(array $bags): void {
        foreach ($bags as $bag) {
            if (!$bag->items[0] || !$bag->items[0]->name) {
                continue;
            }

            echo $bag->items[0]->name;
        }
    }
}
"#;
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }

    backend.update_ast(uri, text);
    // Go through the full slow-diagnostic pass, not the single collector:
    // it is what activates the forward walker's diagnostic scope cache, and
    // the defect lives in what that pre-pass records.
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);

    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.is_empty(),
        "a guarded array index on a property path must keep the element type, got: {:?}",
        messages
    );
}

#[cfg(feature = "laravel")]
#[test]
fn guarded_relation_collection_index_resolves_through_relation_hops() {
    // The Eloquent shape of the same defect: `$sub->translations[0]` guarded
    // by a `||` chain.  An Eloquent model answers any unknown property, so
    // the bogus `translations["0"]` member lookup resolves rather than
    // failing, poisoning the key for the reads that follow.
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Illuminate\\": "illuminate/" } } }"#,
        &[
            (
                "illuminate/Database/Eloquent/Model.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

class Model {
    public function __get(string $key): mixed { return null; }
}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/HasMany.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Relations/BelongsTo.php",
                r#"<?php
namespace Illuminate\Database\Eloquent\Relations;

/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class BelongsTo {}
"#,
            ),
            (
                "illuminate/Database/Eloquent/Collection.php",
                r#"<?php
namespace Illuminate\Database\Eloquent;

/**
 * @template TKey of array-key
 * @template TModel
 */
class Collection implements \ArrayAccess {}
"#,
            ),
            (
                "src/CategoryTranslation.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;

class CategoryTranslation extends Model {
    public string $name;
}
"#,
            ),
            (
                "src/Category.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Category extends Model {
    /** @return HasMany<CategoryTranslation, $this> */
    public function translations(): HasMany { return $this->hasMany(CategoryTranslation::class); }
}
"#,
            ),
            (
                "src/Subcategory.php",
                r#"<?php
namespace App;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Subcategory extends Model {
    /** @return BelongsTo<Category, $this> */
    public function category(): BelongsTo { return $this->belongsTo(Category::class); }

    /** @return HasMany<CategoryTranslation, $this> */
    public function translations(): HasMany { return $this->hasMany(CategoryTranslation::class); }
}
"#,
            ),
        ],
    );

    let uri = "file:///consumer.php";
    let text = r#"<?php
use App\Subcategory;

class Export {
    public function map(Subcategory $subcategory): string {
        if (
            !$subcategory->category
            || !$subcategory->translations[0]
            || !$subcategory->translations[0]->name
            || !$subcategory->category->translations[0]
            || !$subcategory->category->translations[0]->name
        ) {
            return '';
        }

        return $subcategory->translations[0]->name
            . $subcategory->category->translations[0]->name;
    }
}
"#;
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }

    backend.update_ast(uri, text);
    // Go through the full slow-diagnostic pass, not the single collector:
    // it is what activates the forward walker's diagnostic scope cache, and
    // the defect lives in what that pre-pass records.
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);

    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.is_empty(),
        "guarded relation-collection indexes must resolve across relation hops, got: {:?}",
        messages
    );
}

// ─── Class-strings reached through a bare namespace import ──────────────────

/// `Support\Pen::class` behind a bare `use App\Support;` names the same
/// class as `\App\Support\Pen::class` does.  Whichever way it is written,
/// the class-string has to carry the FQCN: the factory that receives it
/// resolves the name from wherever *it* lives, which has no import for a
/// class the class-string travelled in from.
#[test]
fn a_class_string_via_a_namespace_import_keeps_its_fqcn_through_a_factory() {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/", "Consumer\\": "consumer/" } } }"#,
        &[(
            "src/Support/Pen.php",
            r#"<?php
namespace App\Support;

class Pen {
    public function write(): string { return 'ink'; }
}
"#,
        )],
    );

    // The consumer namespace has a `Pen` of its own, so a class-string
    // that kept only the short name resolves to the wrong class here.
    let uri = Uri::from_file_path(dir.path().join("consumer/Factory.php"))
        .unwrap()
        .to_string();
    let uri = uri.as_str();
    let text = r#"<?php
namespace Consumer;

use App\Support;

class Pen {}

class Factory
{
    /**
     * @template TObj of object
     * @param class-string<TObj> $class
     * @return TObj
     */
    public function make(string $class): object { return new $class(); }

    public function demo(): void
    {
        $viaImport = Support\Pen::class;
        $this->make($viaImport)->write();

        $viaFqcn = \App\Support\Pen::class;
        $this->make($viaFqcn)->write();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "write() is declared on App\\Support\\Pen, got: {diags:?}"
    );
}

/// `assert($this instanceof Sub)` proves `$this` is the subclass for the
/// rest of the method, so the members `Sub` adds resolve there the way
/// they do for any other narrowed subject.
#[test]
fn assert_instanceof_narrows_this_to_a_subclass() {
    let backend = create_test_backend();
    let uri = "file:///this_instanceof.php";
    let text = r#"<?php
namespace App;

class Base
{
    public function shared(): void {}
}

class Sub extends Base
{
    public function extra(): void {}
}

class Host extends Base
{
    public function narrowed(): void
    {
        assert($this instanceof Sub);
        $this->extra();
        $this->shared();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "extra() is declared on the asserted Sub, got: {diags:?}"
    );
}

/// Without the assertion the same call is still reported: narrowing
/// `$this` must not become a blanket excuse for unresolved members.
#[test]
fn an_unasserted_subclass_member_on_this_is_still_reported() {
    let backend = create_test_backend();
    let uri = "file:///this_no_assert.php";
    let text = r#"<?php
namespace App;

class Base
{
    public function shared(): void {}
}

class Sub extends Base
{
    public function extra(): void {}
}

class Host extends Base
{
    public function plain(): void
    {
        $this->extra();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "extra() is not declared on Host, got: {diags:?}"
    );
}

/// A builder method chained onto an Eloquent relation keeps the chain
/// resolvable: `Relation::__call` forwards to the query builder and
/// returns the relation, so `->withTrashed()->first()` continues through
/// the relation's inherited `@mixin Builder<Author>` to the model.
///
/// `Relation::__call` is declared `@return mixed`, so a chain step whose
/// type cannot be pinned down falls through to it and resolves to
/// nothing, which is what this guards against.
#[cfg(feature = "laravel")]
#[test]
fn chained_builder_method_on_a_relation_keeps_the_chain_resolvable() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Illuminate\Support\Traits {
    trait ForwardsCalls {}
}
namespace Illuminate\Database\Eloquent {
    abstract class Model {
        /**
         * @template TRelatedModel of \Illuminate\Database\Eloquent\Model
         * @param class-string<TRelatedModel> $related
         * @return \Illuminate\Database\Eloquent\Relations\BelongsTo<TRelatedModel, $this>
         */
        protected function belongsTo(string $related, string $foreign = '', string $owner = '') {}
    }
    /** @template TModel of \Illuminate\Database\Eloquent\Model */
    class Builder {
        /** @return TModel|null */
        public function first() {}
    }
    /**
     * @method static \Illuminate\Database\Eloquent\Builder<static> withTrashed()
     */
    trait SoftDeletes {}
}
namespace Illuminate\Database\Eloquent\Relations {
    use Illuminate\Support\Traits\ForwardsCalls;
    /**
     * @template TRelatedModel of \Illuminate\Database\Eloquent\Model
     * @template TDeclaringModel of \Illuminate\Database\Eloquent\Model
     * @mixin \Illuminate\Database\Eloquent\Builder<TRelatedModel>
     */
    abstract class Relation {
        use ForwardsCalls;

        /** @return mixed */
        public function __call($method, $parameters) {}
    }
    /**
     * @template TRelatedModel of \Illuminate\Database\Eloquent\Model
     * @template TDeclaringModel of \Illuminate\Database\Eloquent\Model
     * @extends Relation<TRelatedModel, TDeclaringModel>
     */
    class BelongsTo extends Relation {}
}
namespace App {
    use Illuminate\Database\Eloquent\Model;
    use Illuminate\Database\Eloquent\SoftDeletes;

    class Author extends Model {
        use SoftDeletes;

        public function displayName(): string { return ''; }
    }

    class Post extends Model {
        public function authorName(): string
        {
            return $this->belongsTo(Author::class)->withTrashed()->first()->displayName();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "belongsTo()->withTrashed()->first()->displayName() should resolve end to end, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Docblock references: `@see` versus PHPUnit coverage metadata
// ═══════════════════════════════════════════════════════════════════════════

/// `@see` legally carries prose and naming suggestions besides an FQSEN, so a
/// member it names need not exist. All three spellings the tag accepts are
/// covered: `::`, the legacy `#` fragment, and `self::`.
#[test]
fn no_diagnostic_for_see_member_that_names_nothing() {
    let backend = create_test_backend();
    let uri = "file:///see_member.php";
    let text = r#"<?php
class Widget
{
    /**
     * @see Widget::maybeLater as a name we could adopt
     * @see Widget#alsoNotThere for the legacy spelling
     * @see self::neitherThis
     */
    public function encode(): string { return ''; }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a @see member that resolves to nothing must not be flagged, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// PHPUnit coverage metadata shares the `@see` emitter but not its leniency:
/// PHPUnit errors out on a target that names nothing, so a dangling one is a
/// real problem in all three spellings (a `@covers` FQSEN, `@covers ::name`
/// under a `@coversDefaultClass`, and the `#[CoversMethod]` attribute).
/// A coverage target names a method, so the message says so even where the
/// spelling has no `()`.
#[test]
fn flags_a_coverage_target_that_names_nothing() {
    let backend = create_test_backend();
    let uri = "file:///covers_member.php";
    let text = r#"<?php
class Widget
{
    public function encode(): string { return ''; }
}

/**
 * @covers \Widget::nonExistentMethod
 */
class WidgetTest {}

/**
 * @coversDefaultClass \Widget
 */
class DefaultClassTest
{
    /**
     * @covers ::alsoMissing
     */
    public function testThing(): void {}
}

#[\PHPUnit\Framework\Attributes\CoversMethod(Widget::class, 'missingViaAttribute')]
class AttributeTest {}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    for name in ["nonExistentMethod", "alsoMissing", "missingViaAttribute"] {
        assert!(
            diags.iter().any(|d| {
                let message = message_text(&d.message);
                message.starts_with("Method ") && message.contains(&format!("{name}()"))
            }),
            "coverage metadata naming the missing `{name}` must be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }
}

/// A coverage target that does resolve stays quiet, so the check above is not
/// simply flagging every coverage tag.
#[test]
fn no_diagnostic_for_a_coverage_target_that_resolves() {
    let backend = create_test_backend();
    let uri = "file:///covers_ok.php";
    let text = r#"<?php
class Widget
{
    public function encode(): string { return ''; }
}

/**
 * @covers \Widget::encode
 */
class WidgetTest {}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a coverage target that resolves must not be flagged, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// PHPUnit fails a test whose data provider or dependency names no method,
/// so a dangling one is flagged in every spelling.
#[test]
fn flags_a_data_provider_or_dependency_that_names_nothing() {
    let backend = create_test_backend();
    let uri = "file:///provider_missing.php";
    let text = r#"<?php
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\Attributes\Depends;

final class Amounts {}

final class ProviderTest
{
    #[DataProvider('missingProvider')]
    public function testA(int $n): void {}

    #[Depends('testMissing')]
    public function testB(): void {}

    /**
     * @dataProvider missingAnnotated
     */
    public function testC(int $n): void {}

    /**
     * @dataProvider Amounts::missingExternal
     */
    public function testD(int $n): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    for name in [
        "missingProvider",
        "testMissing",
        "missingAnnotated",
        "missingExternal",
    ] {
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains(name)),
            "a data provider or dependency naming the missing `{name}` must be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }
}

/// PHPUnit reaches providers and dependencies through reflection, so neither
/// a non-public provider nor an instance test method named from `static`
/// scope is a problem.
#[test]
fn no_diagnostic_for_a_data_provider_or_dependency_that_resolves() {
    let backend = create_test_backend();
    let uri = "file:///provider_ok.php";
    let text = r#"<?php
use PHPUnit\Framework\Attributes\DataProvider;
use PHPUnit\Framework\Attributes\Depends;

final class ProviderTest
{
    #[DataProvider('cases')]
    #[Depends('testFirst')]
    public function testIt(int $n): void {}

    public function testFirst(): void {}

    /**
     * @dataProvider legacyCases
     * @depends clone testFirst
     */
    public function testLegacy(int $n): void {}

    private static function cases(): array { return [[1]]; }

    public function legacyCases(): array { return [[1]]; }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a data provider or dependency that resolves must not be flagged, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Codeception throws for metadata that names no method, so a dangling
/// hook, provider, or dependency is flagged in every spelling.
#[test]
fn flags_codeception_metadata_that_names_nothing() {
    let backend = create_test_backend();
    let uri = "file:///codeception_missing.php";
    let text = r#"<?php
use Codeception\Attribute\After;
use Codeception\Attribute\Before;
use Codeception\Attribute\DataProvider;
use Codeception\Attribute\Depends;
use Codeception\Attribute\Prepare;

final class SignupCest
{
    public function signUp($I): void {}
}

final class LoginCest
{
    #[Before('missingBefore')]
    #[After('openForm', 'missingAfter')]
    #[Prepare('missingPrepare')]
    #[DataProvider('missingProvider')]
    #[Depends('missingTest', 'SignupCest:missingSignature')]
    public function logIn($I, $example): void {}

    #[Depends(SignupCest::class . ':missingConcatenated')]
    public function logInAgain($I): void {}

    /**
     * @before missingAnnotatedBefore
     * @prepare missingAnnotatedPrepare
     * @depends SignupCest:missingAnnotatedSignature
     */
    public function logInOnceMore($I): void {}

    protected function openForm($I): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    for name in [
        "missingBefore",
        "missingAfter",
        "missingPrepare",
        "missingProvider",
        "missingTest",
        "missingSignature",
        "missingConcatenated",
        "missingAnnotatedBefore",
        "missingAnnotatedPrepare",
        "missingAnnotatedSignature",
    ] {
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains(name)),
            "Codeception metadata naming the missing `{name}` must be flagged, got: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }
    assert_eq!(diags.len(), 10, "only the missing names are flagged");
}

/// Codeception reaches the methods it is told of by reflection, so a
/// protected or private one is fine.  A dependency on a Cept or a Gherkin
/// scenario names no method at all, nor does PHPUnit's `@before` marker.
#[test]
fn no_diagnostic_for_codeception_metadata_that_resolves() {
    let backend = create_test_backend();
    let uri = "file:///codeception_ok.php";
    let text = r#"<?php
use Codeception\Attribute\After;
use Codeception\Attribute\Before;
use Codeception\Attribute\DataProvider;
use Codeception\Attribute\Depends;

final class LoginCest
{
    #[Before('openForm')]
    #[After('closeForm')]
    #[DataProvider('rows')]
    #[Depends('signUp', 'LoginCept', 'login:User logs in')]
    public function logIn($I, $example): void {}

    public function signUp($I): void {}

    /**
     * @before openForm
     * @depends signUp
     * @depends LoginCept
     */
    public function logInAgain($I): void {}

    /**
     * @before
     * Seeds the database.
     */
    public function seed(): void {}

    protected function openForm($I): void {}

    private function closeForm($I): void {}

    private static function rows(): array { return [[1]]; }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Codeception metadata that resolves must not be flagged, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// A member read off a class constant must resolve against the type the
/// constant holds, not the class that declares the constant: an enum case
/// stashed in a `const` still exposes `->value`, whether the constant is
/// untyped, PHP 8.3-typed, read through `self::`/`static::`, or read
/// through the class name directly.
#[test]
fn member_read_off_class_constant_resolves_to_held_type_not_declaring_class() {
    let backend = create_test_backend();
    let uri = "file:///const_holds_enum.php";
    let text = r#"<?php
enum Kind: string
{
    case A = 'a';
}

class Matrix
{
    public const Kind TYPED = Kind::A;
    public const UNTYPED = Kind::A;

    public function all(): void
    {
        echo self::TYPED->value;
        echo self::UNTYPED->value;
        echo static::TYPED->value;
        echo Matrix::TYPED->value;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "`value` on an enum case held in a class constant must not be flagged, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// A property hook body is its own scope: `$this` is the class that
/// declares the hook, not whichever body the diagnostic walk visited
/// last.  Without a walk of its own, the scope snapshot in force inside
/// the hook was the previous method's, so every `$this->member` written
/// in a hook was flagged against the wrong class.
#[test]
fn property_hook_body_resolves_this_against_its_own_class() {
    let backend = create_test_backend();
    let uri = "file:///hook_this.php";
    let text = r#"<?php
class Price
{
    public function format(): string
    {
        return '0';
    }
}

class Item
{
    public string $label {
        get {
            $p = $this->price;
            return $p->format();
        }
        set(Price $value) {
            $this->stored = $value->format();
        }
    }

    public string $short {
        get => $this->price->format();
    }

    public Price $price;
    public string $stored;
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "members read through `$this` inside a property hook must resolve, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// `Base::$prop::get()` is the PHP 8.4 spelling for invoking a property's
/// hook.  It parses as a static method call on a static property access,
/// but neither half is static: `$prop` is an instance property and `get`
/// names its hook, so reading it literally reported both as missing
/// members of the parent class.
#[test]
fn parent_hook_invocation_is_not_a_static_member_lookup() {
    let backend = create_test_backend();
    let uri = "file:///parent_hook.php";
    let text = r#"<?php
class Base
{
    public string $label {
        get => 'base';
    }

    public string $tag {
        get => 'tag';
        set { $this->tag = $value; }
    }
}

class Child extends Base
{
    public string $label {
        get => parent::$label::get() . '!';
    }

    public string $tag {
        get => parent::$tag::get();
        set { parent::$tag::set($value); }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "a parent hook invocation must not be read as a static member lookup, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// A constructor-promoted property's hooks live in the parameter list
/// rather than as a `Property::Hooked` class member, so they need the same
/// scope seeding: `$this` is the declaring class and a `set` hook receives
/// `$value` typed as the property.
#[test]
fn promoted_property_hook_body_resolves_this_against_its_own_class() {
    let backend = create_test_backend();
    let uri = "file:///promoted_hook_this.php";
    let text = r#"<?php
class Price
{
    public function format(): string
    {
        return '0';
    }
}

class Item
{
    public string $stored = '';

    public function __construct(
        public Price $price,
        public Price $latest {
            get => $this->price;
            set {
                $this->stored = $value->format();
            }
        },
    ) {}
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "members read inside a promoted property's hook must resolve, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// A hook on an untyped property still gets a working scope.  There is no
/// hint to type the implicit `$value` from, so it is recorded as existing
/// without a type rather than left out of scope entirely.
#[test]
fn untyped_hooked_property_body_reports_nothing() {
    let backend = create_test_backend();
    let uri = "file:///untyped_hook.php";
    let text = r#"<?php
class Config
{
    public $foo = 'test' {
        set {
            $this->foo = $value;
        }
    }

    public $bar = !false {
        set {
            $this->bar = $value;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "an untyped hooked property must not report anything, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// Walking hook bodies must not blunt the diagnostics inside them.  A
/// `self::$prop` write where `$prop` is an instance property is a real
/// error (PHP fatals with "Access to undeclared static property"), and it
/// stays reported now that the body is analysed.
#[test]
fn a_static_write_to_an_instance_property_inside_a_hook_is_still_reported() {
    let backend = create_test_backend();
    let uri = "file:///hook_static_write.php";
    let text = r#"<?php
class Counter
{
    public int $counter {
        get {
            return $this->counter + 1;
        }
        set {
            self::$counter = $value;
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "self::$counter names no static property, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
    assert_eq!(diags[0].range.start.line, 8);
}

/// A closure embedded in an arrow-bodied hook is its own scope.  The hook
/// walk used to treat the arrow form as "a single expression with nothing
/// to assign" and stop there, so the closure's parameters never got a
/// snapshot and every member access on them was skipped fail-open.
#[test]
fn closure_inside_an_arrow_bodied_hook_is_checked() {
    let backend = create_test_backend();
    let uri = "file:///arrow_hook_closure.php";
    let text = r#"<?php
class Part
{
    public function format(): string
    {
        return '';
    }
}

class Bag
{
    /** @var Part[] */
    private array $parts = [];

    public array $formatted {
        get => array_map(fn (Part $p) => $p->nope(), $this->parts);
    }

    public array $listed {
        get => array_map(function (Part $p) {
            return $p->format();
        }, $this->parts);
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        diags.len(),
        1,
        "only the bogus `nope()` call should be flagged, got: {:?}",
        messages
    );
    assert!(
        messages[0].contains("nope"),
        "the diagnostic should name `nope`, got: {:?}",
        messages
    );
}

/// `self` in a member's declared type names the class the member was read
/// off, not the class the reading code sits in.  Resolving it against the
/// enclosing class made the lookup report a method missing from a class
/// the code never mentions.
#[test]
fn a_self_returning_getter_is_not_attributed_to_the_enclosing_class() {
    let backend = create_test_backend();
    let uri = "file:///self_return.php";
    let diags = unknown_member_diagnostics_with_scope_cache(
        &backend,
        uri,
        r#"<?php
interface Scope
{
    public function getParentScope(): ?self;

    public function hasExpressionType(string $expr): bool;
}

class Reader
{
    public function run(Scope $scope): void
    {
        if ($scope->getParentScope() !== null) {
            echo $scope->getParentScope()->hasExpressionType('x') ? 'y' : 'n';
        }
    }
}
"#,
    );
    assert!(
        diags.is_empty(),
        "the guarded chain resolves to Scope, not to Reader. Got: {:?}",
        diags,
    );
}

/// An element of a static array property is a subject in its own right:
/// `self::$map['k']` reads the element, not a static member literally
/// named `$map['k']`.  Failing to split it made the lookup answer with
/// the enclosing class and report a method missing from it.
#[test]
fn an_element_of_a_static_array_property_resolves_to_the_element_type() {
    let backend = create_test_backend();
    let uri = "file:///static_array_element.php";
    let diags = unknown_member_diagnostics_with_scope_cache(
        &backend,
        uri,
        r#"<?php
class Anon
{
    public function getDisplayName(): string { return 'x'; }
}

class Provider
{
    /** @var array<string, Anon> */
    private static array $anonymousClasses = [];

    public function name(string $className): string
    {
        if (isset(self::$anonymousClasses[$className])) {
            return self::$anonymousClasses[$className]->getDisplayName();
        }
        return $className;
    }
}
"#,
    );
    assert!(
        diags.is_empty(),
        "the element is an Anon, not the Provider. Got: {:?}",
        diags,
    );
}

/// A namespaced class named `Exception` that extends the global `\Exception`
/// still inherits its members.
///
/// The parent reference is written `\Exception`, but the leading backslash
/// is not part of the name that gets stored, so resolving the stored
/// `Exception` from inside `Nette\Neon` can land back on the class itself.
/// The cycle-breaker then cuts the chain and every inherited member goes
/// missing — `Nette\Neon\Exception::getMessage()` reported as unknown.
#[tokio::test]
async fn namespaced_exception_subclass_inherits_global_exception_members() {
    let backend = create_test_backend_with_exception_stubs();

    let parent = r#"<?php

namespace Nette\Neon;

class Exception extends \Exception
{
}
"#;
    backend.update_ast("file:///vendor/nette/neon/src/Neon/Exception.php", parent);

    let php = r#"<?php

namespace PHPStan\DependencyInjection;

use Nette\Neon\Exception;

class NeonAdapter
{
    public function load(Exception $e): string
    {
        return $e->getMessage();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///src/NeonAdapter.php", php);
    let msgs: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        msgs.is_empty(),
        "getMessage() is inherited from the global \\Exception, got: {msgs:?}"
    );
}

/// A guard on an array element addressed by a computed offset describes
/// every later read written the same way, including the one that reads a
/// member straight off it.
#[test]
fn a_computed_element_read_sees_the_guard_that_narrowed_it() {
    let backend = create_test_backend();

    let php = r#"<?php

class Stmt {}

class IfStmt extends Stmt
{
    /** @var list<Stmt> */
    public array $elseifs = [];
}

/** @param list<Stmt> $statements */
function probe(array $statements, int $count): void
{
    if (!$statements[$count - 2] instanceof IfStmt) {
        return;
    }
    $if = $statements[$count - 2];
    echo count($if->elseifs);
    echo count($statements[$count - 2]->elseifs);
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, "file:///computed.php", php);
    let msgs: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        msgs.is_empty(),
        "the guard narrows both reads, got: {msgs:?}"
    );
}

/// An assignment replaces whatever the variable held, so a right-hand
/// side that resolves to nothing leaves it unknown rather than still
/// carrying the type it was initialised with.
#[test]
fn an_unresolvable_assignment_drops_the_variables_previous_type() {
    let backend = create_test_backend();

    let php = r#"<?php

class Scope
{
    public function merge(Scope $other): Scope { return $this; }
}

function accumulate(array $ends): ?Scope
{
    $acc = null;
    foreach ($ends as $end) {
        $endScope = $end->getScope();
        if ($acc === null) {
            $acc = $endScope;
            continue;
        }
        $acc = $acc->merge($endScope);
    }

    return $acc;
}
"#;
    backend.update_ast("file:///accumulate.php", php);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics("file:///accumulate.php", php, &mut diags);
    let msgs: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        msgs.is_empty(),
        "`$acc` no longer holds the initial null, got: {msgs:?}"
    );
}

/// The property case of the above: a write through a property path whose
/// right-hand side resolves to nothing must drop the property's narrowed
/// key rather than leave the pre-write `instanceof` narrowing in place.
/// Unlike a plain variable, the correct fallback here is the property's
/// declared type (`A|C`), so `onlyC()` on the un-narrowed `C` arm must not
/// be flagged.
#[test]
fn an_unresolvable_property_assignment_drops_the_propertys_narrowing() {
    let backend = create_test_backend();

    let php = r#"<?php

class A {}
class C
{
    public function onlyC(): void {}
}

class Holder
{
    /** @var A|C */
    public $prop;

    public function f($u): void
    {
        if ($this->prop instanceof A) {
            $this->prop = $u->make();
            $this->prop->onlyC();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, "file:///holder.php", php);
    let msgs: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        msgs.is_empty(),
        "the write drops the stale `A` narrowing, got: {msgs:?}"
    );
}

/// An array filled through the `array_merge` accumulator idiom keeps the
/// element type of what was merged into it, so reading one entry back out by
/// a variable index resolves to that element.
///
/// The `[]` the accumulator starts as is the whole difficulty: reading only
/// `array_merge`'s first argument answered "the empty array" for every
/// following pass through the loop, which left `$arraysToProcess[$i]` — and
/// the `foreach` over the array itself — with no type at all.
#[test]
fn array_merge_accumulator_types_its_entries_for_a_variable_index() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///merge_accumulator.php";
    let text = r#"<?php

class ConstantArrayType
{
    /** @return list<string> */
    public function getKeyTypes(): array { return []; }
}

interface TypeNode
{
    /** @return list<ConstantArrayType> */
    public function getConstantArrays(): array;
}

class Combinator
{
    /**
     * @param list<TypeNode> $constantArrays
     * @param array<int, array<int, int>> $eligibleCombinations
     */
    public function reduce(array $constantArrays, array $eligibleCombinations): void
    {
        $arraysToProcess = [];
        foreach ($constantArrays as $constantArray) {
            $arraysToProcess = array_merge($arraysToProcess, $constantArray->getConstantArrays());
        }

        foreach ($arraysToProcess as $arrayToProcess) {
            $arrayToProcess->getKeyTypes();
        }

        foreach ($eligibleCombinations as $i => $other) {
            if (!array_key_exists($i, $arraysToProcess)) {
                continue;
            }
            foreach ($other as $j => $count) {
                if (!array_key_exists($j, $arraysToProcess)) {
                    continue;
                }
                $arraysToProcess[$i]->getKeyTypes();
                $arraysToProcess[$j]->getKeyTypes();
            }
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let msgs: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        msgs.is_empty(),
        "every read off the accumulator is a ConstantArrayType, got: {msgs:?}"
    );
}

// ─── get_class() identity checks accept the subjects instanceof does ────────

/// `get_class($x) === C::class` asks the same question `$x instanceof C`
/// does, only more strictly, so it has to narrow the same subjects: a
/// property fetch and an array dim, not just a plain variable.
#[test]
fn get_class_identity_narrows_a_property_fetch() {
    let backend = create_test_backend();
    let uri = "file:///get_class_property.php";
    let text = r#"<?php
class Base {}
class Sub extends Base {
    public function only(): int { return 1; }
}
class Holder {
    public ?Base $held = null;

    public function f(): int {
        if (get_class($this->held) === Sub::class) {
            return $this->held->only();
        }
        return 0;
    }
}
"#;

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "the identity check pins the property to Sub, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn get_class_identity_narrows_an_array_element() {
    let backend = create_test_backend();
    let uri = "file:///get_class_dim.php";
    let text = r#"<?php
class Base {}
class Sub extends Base {
    public function only(): int { return 1; }
}

/** @param array<Base> $types */
function f(array $types): int {
    if (get_class($types[0]) === Sub::class) {
        return $types[0]->only();
    }
    return 0;
}
"#;

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "the identity check pins the element to Sub, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// A `mixed` subject is an answer, not a resolution failure
// ═══════════════════════════════════════════════════════════════════════════

/// The values PHP leaves open — an undescribed array's elements, a
/// `@return mixed` accessor's result, a `mixed` parameter — all resolve to
/// `mixed`, and a member read off one of them is unverifiable because the
/// codebase never said what it holds. The diagnostic names `mixed` so the
/// reader knows to reach for an annotation, rather than reading it as the
/// type engine having come up short.
#[test]
fn a_mixed_subject_is_reported_as_mixed_not_as_unresolved() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///mixed_subject.php";
    let text = r#"<?php
/** @return mixed */
function attribute(string $key) { return null; }

function probe(array $types, mixed $declared): void
{
    foreach ($types as $type) {
        echo $type->describe();
    }
    echo attribute('key')->describe();
    echo $declared->describe();
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        diags.len(),
        3,
        "each of the three reads is unverifiable: {messages:?}"
    );
    assert!(
        diags
            .iter()
            .all(|d| message_text(&d.message).contains("is mixed")),
        "every subject here resolved to `mixed`: {messages:?}"
    );
    assert!(
        diags
            .iter()
            .all(|d| d.severity == Some(DiagnosticSeverity::Hint)),
        "a gap in the codebase's annotations is a hint, not an error: {diags:?}"
    );
}

/// A subject the type engine genuinely could not work out still says so, so
/// the two stay distinguishable.
#[test]
fn a_subject_the_engine_cannot_work_out_still_says_so() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///unresolved_subject.php";
    let text = r#"<?php
function probe(): void
{
    echo $undeclared->describe();
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "nothing typed `$undeclared` at all: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// `isset(self::$cache[$key])` proves the offset is there, so the member
/// access it guards resolves against the property's declared element type.
/// Nothing ever assigns a static property a scope entry, so the key
/// `self::$cache[$key]` used to come back unresolved and the guarded call
/// was reported as a member access on an untypeable subject.
#[test]
fn isset_on_a_static_property_offset_types_the_read_it_guards() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Reflection {
    public function getDisplayName(): string { return ''; }
}

class Provider {
    /** @var Reflection[] */
    private static array $anonymousClasses = [];

    /** @var Reflection[] */
    private array $instanceClasses = [];

    public function viaStatic(string $className): string {
        if (isset(self::$anonymousClasses[$className])) {
            return self::$anonymousClasses[$className]->getDisplayName();
        }
        return '';
    }

    public function viaInstance(string $className): string {
        if (isset($this->instanceClasses[$className])) {
            return $this->instanceClasses[$className]->getDisplayName();
        }
        return '';
    }
}
"#;
    // The narrowing this depends on is recorded by the forward walk, so
    // the whole diagnostic pipeline has to run rather than the
    // unknown-member collector on its own.
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    diags.retain(|d| {
        d.code
            .as_ref()
            .is_some_and(|c| matches!(c, Code::String(s) if s == "unresolved_member_access"))
    });
    assert!(
        diags.is_empty(),
        "both guarded reads resolve to Reflection, got: {diags:?}",
    );
}

/// A member whose name PHP only works out at runtime names nothing a
/// static lookup can find, so the read is `mixed` — the type that admits
/// every value — and the diagnostic on a member of it says so.  Reporting
/// it as unresolved instead pointed at a gap in the type engine that was
/// never there, sending the reader hunting for one.
#[test]
fn a_member_named_at_runtime_is_mixed_rather_than_unresolved() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
class Certainty {
    public static self $shared;
    public const KIND = 'yes';
    public self $inner;
    public static function createYes(): self { return new self(); }
    public function describe(): string { return ''; }
}

function test(Certainty $c, string $name): void {
    $viaStaticCall = Certainty::{$name}();
    $viaStaticCall->describe();

    $viaMethodCall = $c->{$name}();
    $viaMethodCall->describe();

    $viaVariableMethod = $c->$name();
    $viaVariableMethod->describe();

    $viaProperty = $c->{$name};
    $viaProperty->describe();

    $viaStaticProperty = Certainty::${$name};
    $viaStaticProperty->describe();

    $viaClassConstant = Certainty::{$name};
    $viaClassConstant->describe();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    for subject in [
        "$viaStaticCall",
        "$viaMethodCall",
        "$viaVariableMethod",
        "$viaProperty",
        "$viaStaticProperty",
        "$viaClassConstant",
    ] {
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains(subject)
                    && message_text(&d.message).contains("is mixed")),
            "expected `{subject}` to be reported as 'mixed', got: {diags:?}",
        );
    }
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("could not be resolved")),
        "no runtime-named member should be reported as unresolved, got: {diags:?}",
    );
}

/// A member named by a variable that holds known literals names each of
/// them, wherever the access sits in a chain: `$row->{$column}` is the
/// union of the properties `$column` can name, and `$row->$getter()` the
/// union of what the methods return.
#[test]
fn a_member_named_by_a_literal_variable_resolves_in_a_chain() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///dynamic_chain.php";
    let text = r#"<?php
class Decimal {
    public function equals(Decimal $other): bool { return true; }
}
class Money {
    public function equals(Decimal $other): bool { return true; }
}
class ProductPrice {
    public Decimal $price;
    public Money $member_price;
    public function getD(): Decimal { return new Decimal(); }
    public function getM(): Money { return new Money(); }
    public function __call(string $name, array $args): mixed { return null; }
}

/** @param array{price: Decimal, member_price: Decimal} $prices */
function differences(ProductPrice $price, array $prices): void {
    foreach ($prices as $column => $amount) {
        $price->{$column}->equals($amount);
        $price->$column->equals($amount);
    }
}

function single(ProductPrice $p, Decimal $d, bool $flag): void {
    $name = 'getD';
    $p->$name()->equals($d);
    $p->{$name}()->equals($d);
    $both = $flag ? 'getD' : 'getM';
    $p->$both()->equals($d);
    $p->{'price'}->equals($d);
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every dynamic member names known members, got: {diags:?}"
    );

    // A method none of the named members has is still reported.
    let text_missing = r#"<?php
class Decimal {}
class Money {}
class ProductPrice {
    public Decimal $price;
    public Money $member_price;
}

function differences(ProductPrice $price, Decimal $d, bool $flag): void {
    $column = $flag ? 'price' : 'member_price';
    $price->{$column}->equals($d);
}
"#;
    let backend = create_test_backend();
    let diags =
        unknown_member_diagnostics(&backend, "file:///dynamic_chain_missing.php", text_missing);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("equals")
                && message_text(&d.message).contains("Decimal, Money")),
        "`equals` is missing on both members of the union, got: {diags:?}",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Narrowing a subject that is not a plain variable
// ═══════════════════════════════════════════════════════════════════════════

/// `if ($this instanceof Subclass)` narrows `$this` exactly as an
/// `instanceof` on a parameter narrows that, so a subclass member is
/// resolvable inside the branch.  Reading any property of `$this` earlier in
/// the body must not cost the branch its narrowing: the resolution the read
/// cached was made outside the branch.
#[test]
fn reading_a_property_of_this_keeps_a_later_instanceof_on_this() {
    let backend = create_test_backend();
    let uri = "file:///narrow_this.php";
    let text = r#"<?php
class BaseType {
    public string $className = '';

    public function describe(): string
    {
        $description = $this->className;
        if ($this instanceof GenericType) {
            $description .= implode(', ', $this->getTypes());
        }

        return $description;
    }
}

class GenericType extends BaseType {
    /** @return list<string> */
    public function getTypes(): array { return []; }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "the instanceof branch should resolve the subclass method, got: {diags:?}",
    );
}

/// `$this` handed to a call is the type a check proved it to be, as a
/// variable holding it is, so a template bound from it names the subclass.
#[test]
fn this_passed_to_a_call_keeps_its_narrowed_type() {
    let backend = create_test_backend();
    let uri = "file:///narrow_this_argument.php";
    let text = r#"<?php
/** @template T of object
 * @param T $x
 * @return T */
function pick(object $x): object { return $x; }

class Picker {
    /** @template T of object
     * @param T $x
     * @return T */
    public static function choose(object $x): object { return $x; }
}

class Base {
    public function run(): void {
        pick($this)->nopeOutside();
        if ($this instanceof Child) {
            pick($this)->onlyChild();
            pick($this)->nopeFunction();
            Picker::choose($this)->onlyChild();
            Picker::choose($this)->nopeStatic();
            $picked = pick($this);
            $picked->onlyChild();
            $picked->nopeAssigned();
        }
    }
}
class Child extends Base {
    public function onlyChild(): void {}
}
"#;
    let messages: Vec<String> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .into_iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert_eq!(messages.len(), 4, "got: {messages:?}");
    for method in ["nopeFunction", "nopeStatic", "nopeAssigned"] {
        assert!(
            messages
                .iter()
                .any(|m| m.contains(method) && m.contains("Child")),
            "`{method}` should be reported on `Child`, got: {messages:?}",
        );
    }
    assert!(
        messages
            .iter()
            .any(|m| m.contains("nopeOutside") && m.contains("Base")),
        "outside the check `$this` is a `Base`, got: {messages:?}",
    );
}

/// A template bound through what a class extends sees past `$this`, whether
/// it is the plain object, one a check has split into alternatives, or one
/// narrowed to an interface.
#[test]
fn this_binds_a_template_through_the_class_it_extends() {
    let backend = create_test_backend();
    let uri = "file:///this_generic_argument.php";
    let text = r#"<?php
class Row {}
interface Marked {}

/** @template T of object */
abstract class Mapper {}

/** @template T of object
 * @param Mapper<T> $mapper
 * @return T */
function rowOf(Mapper $mapper): object { return new Row(); }

/** @extends Mapper<Row> */
class RowMapper extends Mapper {
    public function run(): void {
        rowOf($this)->nopePlain();
        $self = $this;
        rowOf($self)->nopeVariable();
        if ($this instanceof Marked) {
            rowOf($this)->nopeMarked();
        }
    }
    public function merged(): void {
        if ($this instanceof SpecialMapper) { echo 'special'; }
        rowOf($this)->nopeMerged();
    }
}
class SpecialMapper extends RowMapper {}
"#;
    let messages: Vec<String> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .into_iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert_eq!(messages.len(), 4, "got: {messages:?}");
    for method in ["nopePlain", "nopeVariable", "nopeMarked", "nopeMerged"] {
        assert!(
            messages
                .iter()
                .any(|m| m.contains(method) && m.contains("Row::")),
            "`{method}` should be reported on `Row`, got: {messages:?}",
        );
    }
}

/// An `&&` chain narrows an array element read through a property
/// (`$this->unsealed[0]`) for its own later operands, with no block to key
/// the narrowing on.  A member access that resolved the subject once for the
/// whole method body never saw it, and the re-resolution that recovers it
/// was reached only for bare variables.
#[test]
fn an_and_chain_narrows_an_element_of_a_property_for_its_later_operands() {
    let backend = create_test_backend();
    let uri = "file:///narrow_element.php";
    let text = r#"<?php
class TypeNode {
    public function describe(): string { return ''; }
}

class MixedTypeNode extends TypeNode {
    public function isExplicitMixed(): bool { return false; }
}

class ShapeType {
    /** @var array{TypeNode, TypeNode}|null */
    private ?array $unsealed = null;

    public function describeKey(): string
    {
        if ($this->unsealed === null) {
            return '';
        }

        $keyDescription = $this->unsealed[0]->describe();
        $isMixedKey = $this->unsealed[0] instanceof MixedTypeNode
            && $keyDescription === 'mixed'
            && !$this->unsealed[0]->isExplicitMixed();

        return $isMixedKey ? 'mixed' : $keyDescription;
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "the third operand should see what the first proved, got: {diags:?}",
    );
}

/// The same, with a two-hop call chain as the subject.  The resolver built
/// the scope key for such a chain from its written text, which quotes array
/// indices differently from the key the walker records and stops at the
/// first call link, so the narrowed entry was never found.
#[test]
fn an_and_chain_narrows_a_call_chain_subject_for_its_later_operands() {
    let backend = create_test_backend();
    let uri = "file:///narrow_chain.php";
    let text = r#"<?php
class ExprNode {}

class VariableNode extends ExprNode {
    public string $name = '';
}

class Inner {
    public function getExpr(): ExprNode { return new ExprNode(); }
}

class Outer {
    public function getExpr(): Inner { return new Inner(); }
}

class Reader {
    public function read(Outer $expressionType, bool $tracked): string
    {
        if (
            $expressionType->getExpr()->getExpr() instanceof VariableNode
            && $expressionType->getExpr()->getExpr()->name !== ''
            && $tracked
        ) {
            return $expressionType->getExpr()->getExpr()->name;
        }

        return '';
    }

    /** @param list<Inner> $statements */
    public function readIndexed(array $statements): string
    {
        if (
            $statements[0]->getExpr() instanceof VariableNode
            && $statements[0]->getExpr()->name !== ''
        ) {
            return $statements[0]->getExpr()->name;
        }

        return '';
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "the call chain's narrowing should reach every later read, got: {diags:?}",
    );
}

/// An accumulator whose merge call names a member the receiver's class does
/// not declare must report that member, not the receiver.
///
/// `$finalScope = $finalScope->mergeWith($endScope);` inside a loop records
/// the accumulator as unknown, and unknown used to be the top of the join
/// lattice, so the loop's fixed point fed it back into the next walk. By the
/// last walk the seed type was gone and the merge line blamed the receiver
/// instead of naming the method — while every read below it, including ones
/// the interface does declare, reported an unresolvable receiver of its own.
#[test]
fn a_failed_merge_inside_a_loop_names_the_member_it_could_not_find() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        // `MutatingScope` declares `mergeWith()`, so the interface's lack of
        // it is reported as a subtype member.
        cfg.diagnostics.subtype_members = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///merge_loop.php";
    let text = r#"<?php
interface Scope {
    public function hasExpressionType(): bool;
}

interface MutatingScope extends Scope {
    public function mergeWith(?self $other): self;
}

class StatementResult {
    public function getScope(): Scope { return new class implements Scope {
        public function hasExpressionType(): bool { return true; }
    }; }
}

class Merger {
    /** @param list<StatementResult> $ends */
    public function merge(array $ends): void
    {
        $finalScope = null;
        foreach ($ends as $end) {
            $endScope = $end->getScope();
            if ($finalScope === null) {
                $finalScope = $endScope;
                continue;
            }

            $finalScope = $finalScope->mergeWith($endScope);
        }

        if ($finalScope === null) {
            return;
        }

        $finalScope->hasExpressionType();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("mergeWith")
                && message_text(&d.message).contains("not found")
                && message_text(&d.message).contains("Scope")),
        "the merge line should name the method the interface lacks, got: {diags:?}",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("$finalScope")),
        "no read of the accumulator should blame the accumulator itself, got: {diags:?}",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("hasExpressionType")),
        "a member the interface does declare must resolve below the loop, got: {diags:?}",
    );
}

/// The same loop, with a plain variable on the right-hand side instead of a
/// call, must leave the accumulator unknown.
///
/// `$found = $candidate;` where `$candidate` has no type does not *lose* a
/// type — it passes on the answer it already had, which is "could be
/// anything". Standing that aside at the join the way a failed member lookup
/// is stood aside would leave the accumulator holding its `null` seed, and
/// every read below the loop would be reported against `null`.
#[test]
fn an_untyped_assignment_inside_a_loop_leaves_the_accumulator_unknown() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///untyped_loop.php";
    let text = r#"<?php
class Collector {
    public function collect(array $candidates): void
    {
        $found = null;
        foreach ($candidates as $candidate) {
            if (! $candidate instanceof UnindexedNode) {
                continue;
            }

            $found = $candidate;
        }

        if ($found === null) {
            return;
        }

        $found->getName();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("getName")
                && (message_text(&d.message).contains("::null(")
                    || message_text(&d.message).contains("not found"))),
        "an untyped assignment must not leave the `null` seed behind, got: {diags:?}",
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Assignments used as values
// ═══════════════════════════════════════════════════════════════════════════

/// An assignment is an expression, so it can be the receiver of the call
/// that reads it back: `($x = $map[$key])->truthy()`.  The receiver has
/// the type the assignment just wrote, whether the target is a variable,
/// a `??=` variable, or a `??=` array offset, and whether the expression
/// sits in a condition, a `return`, another assignment's value, or a
/// short-circuit chain.
#[test]
fn an_assignment_used_as_a_call_receiver_has_the_type_it_assigned() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///assignment_receiver.php";
    let text = r#"<?php
class Node {
    public function truthy(): bool { return true; }
}

class Registry {
    /** @var array<string, Node> */
    private array $map = [];
    /** @var array<string, Node> */
    private array $cache = [];

    public function plainAssignment(string $key): bool {
        if (($x = $this->map[$key])->truthy()) { return true; }
        return false;
    }

    public function coalesceOnVariable(string $key): bool {
        $cached = null;
        if (($cached ??= $this->map[$key])->truthy()) { return true; }
        return false;
    }

    public function coalesceOnOffset(string $key): bool {
        if (($this->cache[$key] ??= $this->map[$key])->truthy()) { return true; }
        return false;
    }

    public function throughAVariable(string $key): bool {
        $r = $this->cache[$key] ??= $this->map[$key];
        if ($r->truthy()) { return true; }
        return false;
    }

    public function coalesceReadInTheBody(string $key): bool {
        $cached = null;
        if ($cached ??= $this->map[$key]) { return $cached->truthy(); }
        return false;
    }

    public function inAReturn(string $key): bool {
        return ($x = $this->map[$key])->truthy();
    }

    public function inAnotherAssignment(string $key): bool {
        $ok = ($x = $this->map[$key])->truthy();
        return $ok;
    }

    public function inAWhileCondition(string $key): bool {
        while (($x = $this->map[$key])->truthy()) { return true; }
        return false;
    }

    public function inAShortCircuitChain(string $key): bool {
        return $key !== '' && ($x = $this->map[$key])->truthy();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        diags.is_empty(),
        "an assignment used as a call receiver must resolve to what it assigned, got: {diags:?}",
    );
}

/// Members of a bounded method template's bound resolve on everything
/// derived from the parameter: the value itself, a foreach variable over
/// `iterable<T>`, an element of an inline `@var array<T>`, and what a
/// template-returning call hands back.
#[test]
fn no_unknown_member_on_bounded_method_template_values() {
    let backend = create_test_backend();
    let uri = "file:///bounded_method_template_members.php";
    let text = r#"<?php
interface Positioned { public function getPosition(): int; }
class Sorter {
    /**
     * @template T of Positioned
     * @param iterable<T> $items
     * @param T $first
     * @return array<T>
     */
    public function sort($items, $first) {
        $first->getPosition();
        /** @var array<T> $res */
        $res = [];
        foreach ($items as $item) {
            $item->getPosition();
            $res[$item->getPosition()] = $item;
            $res[0]->getPosition();
            $this->keep($item)->getPosition();
        }
        return $res;
    }

    /**
     * @template S of Positioned
     * @param S $value
     * @return S
     */
    private function keep($value) { return $value; }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Bounded template values should resolve their bound's members, got: {diags:?}"
    );
}

/// Two `namespace` blocks importing the same short name from different
/// namespaces each see their own class: through a parameter type, a `new`
/// expression, an inherited parent, and a function's return type.
#[test]
fn override_redeclaring_a_same_named_class_does_not_inherit_the_ancestor_param_docblock() {
    let backend = create_test_backend();
    let text = r#"<?php
namespace P {
    class Box {}
    class Base {
        /** @param Box&\Countable $b */
        public function take(Box $b): void {}
    }
}
namespace Q {
    class Box { public function fromQ(): void {} }
    class Child extends \P\Base {
        public function take(Box $b): void {
            $b->fromQ();
        }
    }
}
"#;

    let diags =
        unknown_member_diagnostics_with_scope_cache(&backend, "file:///override_box.php", text);
    assert!(
        diags.is_empty(),
        "the override's own `Q\\Box` must win, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

#[test]
fn each_namespace_block_resolves_names_through_its_own_imports() {
    let backend = create_test_backend();
    let uri = "file:///blocks.php";
    let text = r#"<?php
namespace X {
    class Foo { public function fromX(): void {} }
}
namespace Y {
    class Foo { public function fromY(): void {} }
}
namespace A {
    use X\Foo;
    class ChildA extends Foo {
        public function run(Foo $f): void {
            $f->fromX();
            (new Foo)->fromX();
            $this->fromX();
        }
    }
    function a(Foo $f): Foo { $f->fromX(); return new Foo(); }
    a(new Foo())->fromX();
}
namespace B {
    use Y\Foo;
    class ChildB extends Foo {
        public function run(Foo $f): void {
            $f->fromY();
            (new Foo)->fromY();
            $this->fromY();
        }
    }
    function b(Foo $f): Foo { $f->fromY(); return new Foo(); }
    b(new Foo())->fromY();
}
"#;

    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "each block should resolve `Foo` through its own import, got: {:?}",
        diags
            .iter()
            .map(|d| (d.range.start.line, &d.message))
            .collect::<Vec<_>>()
    );
}

/// A chain that could not be checked in one method says nothing about the
/// same text in another, where the variable holds a known class.
#[test]
fn a_broken_chain_in_one_method_does_not_hide_one_in_another() {
    let backend = create_test_backend();
    let uri = "file:///broken_chain_scope.php";
    let text = r#"<?php
namespace App;

class Good { public function foo(): Good { return $this; } }

class Service
{
    public function one(Bad $x): void { $x->foo()->bar(); }

    public function two(Good $x): void { $x->foo()->bar(); }
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| d.range.start.line == 9 && message_text(&d.message).contains("::bar(")),
        "`bar()` on `Good` in `two()` should be reported, got: {:?}",
        diags
            .iter()
            .map(|d| (d.range.start.line, &d.message))
            .collect::<Vec<_>>()
    );
}

/// A `use X as Y` target is always fully qualified, so it must not be
/// re-resolved through an earlier import that shares the short name of `X`,
/// and a bare `X` still resolves through that earlier import.
#[test]
fn aliased_import_is_not_resolved_through_same_short_name_import() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Facades/Redis.php",
            "<?php\nnamespace App\\Facades;\nclass Redis {\n    public static function connection(string $name): void {}\n    public function facadeOnly(): void {}\n}\n",
        )],
    );
    backend.update_ast(
        "file:///redis.php",
        "<?php\nclass Redis {\n    const OPT_PREFIX = 2;\n    public function select(int $db): void {}\n}\n",
    );

    let uri = "file:///alias_vs_import.php";
    let text = r#"<?php
namespace App;

use App\Facades\Redis;
use Redis as PhpRedis;

final class Svc {
    public function a(PhpRedis $r): void {
        $x = PhpRedis::OPT_PREFIX;
        $r->select(1);
    }

    public function b(Redis $f): void {
        Redis::connection('cache');
        $f->facadeOnly();
    }
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A fully qualified `\X` is the global class even when an import claims the
/// short name `X`, wherever the resolved name is looked up again.
#[test]
fn fully_qualified_global_class_ignores_same_short_name_import() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Facades/Redis.php",
            "<?php\nnamespace App\\Facades;\nclass Redis {\n    public static function connection(string $name): void {}\n}\n",
        )],
    );
    backend.update_ast(
        "file:///redis.php",
        "<?php\nclass Redis {\n    const OPT_PREFIX = 2;\n    public function select(int $db): void {}\n}\n",
    );

    let uri = "file:///fq_vs_import.php";
    let text = r#"<?php
namespace App;

use App\Facades\Redis;

final class Svc {
    public function c(\Redis $g): \Redis {
        $y = \Redis::OPT_PREFIX;
        $g->select(1);
        $this->c($g)->select(2);
        (new \Redis())->select(3);
        Redis::connection('cache');
        return $g;
    }
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A short name written in source resolves through its import even when a
/// global class shares the short name, in every position a class is named.
#[test]
fn source_class_names_resolve_through_import_over_global_class() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Facades/Redis.php",
            "<?php\nnamespace App\\Facades;\nclass Redis extends \\Exception {\n    public function facadeOnly(): void {}\n}\n",
        )],
    );
    backend.update_ast(
        "file:///redis.php",
        "<?php\nclass Redis {\n    public function select(int $db): void {}\n}\n",
    );

    let uri = "file:///source_names.php";
    let text = r#"<?php
namespace App;

use App\Facades\Redis;

final class Svc {
    public function c(object $o): void {
        (new Redis())->facadeOnly();
        $n = new Redis();
        $n->facadeOnly();
        if ($o instanceof Redis) { $o->facadeOnly(); }
        try {} catch (Redis $e) { $e->facadeOnly(); }
        /** @var Redis $v */
        $v = $o;
        $v->facadeOnly();
        $cls = Redis::class;
        $w = new $cls();
        $w->facadeOnly();
    }
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A closure's parameter and return hints are written in source too, so a
/// short name in them resolves through its import over a global class.
#[test]
fn closure_hints_resolve_through_import_over_global_class() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[(
            "src/Facades/Redis.php",
            "<?php\nnamespace App\\Facades;\nclass Redis {\n    public function facadeOnly(): void {}\n}\n",
        )],
    );
    backend.update_ast(
        "file:///redis.php",
        "<?php\nclass Redis {\n    public function select(int $db): void {}\n}\n",
    );

    let uri = "file:///closure_hints.php";
    let text = r#"<?php
namespace App;

use App\Facades\Redis;

final class Svc {
    public function c(Redis $f): void {
        $byClosure = function (Redis $r): void {
            $r->facadeOnly();
        };
        $byArrow = fn (Redis $r) => $r->facadeOnly();
        (function (): Redis { return new Redis(); })()->facadeOnly();
        (fn (): Redis => new Redis())()->facadeOnly();
    }
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A docblock `object|null` subject is the same type as a native `?object`
/// one, so it is not reported as unresolved.
#[test]
fn docblock_object_or_null_subject_is_not_unresolved() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///object_or_null.php";
    let text = r#"<?php
final class R {
    /** @return object|null */
    public function obj() { return null; }

    public function a(?object $n): void {
        $n->projects ?? [];
        $this->obj()->projects ?? [];
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// A callee first read at the bottom of a longer chain of untyped methods
/// has no budget left for the methods it calls itself.  That cut-off
/// reading must not answer for a later call site that reaches the same
/// callee with budget to spare.
#[test]
fn flags_member_on_untyped_callee_first_read_at_the_depth_cap() {
    let backend = create_test_backend();
    let text = r#"<?php
class Box { public function open(): void {} }
class Factory {
    public static function a() { $value = self::b(); return $value; }
    public static function b() { $value = self::c(); return $value; }
    public static function c() { $value = self::d(); return $value; }
    public static function d() { $value = self::e(); return $value; }
    public static function e() { return new Box(); }
}
function run(): void {
    $box = Factory::d();
    $box->nope();
}
"#;
    let uri = "file:///test.php";
    // Return-type inference reads the callee bodies back from the open file.
    backend
        .open_files()
        .write()
        .insert(uri.to_string(), std::sync::Arc::new(text.to_string()));
    let messages = slow_diagnostic_messages(&backend, uri, text, "unknown_member");
    assert_eq!(messages, ["Method Box::nope() not found"]);
}

/// `Foo::class` passed to a `class-string<T>` parameter binds `T` to the
/// class the file's imports name, not a global class of the same short name.
#[test]
fn class_string_argument_binds_template_through_import() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "Faker\\": "faker/", "App\\": "src/" } } }"#,
        &[
            (
                "faker/Generator.php",
                "<?php\nnamespace Faker;\nclass Generator {\n    public function randomFloat(): float { return 1.0; }\n}\n",
            ),
            (
                "src/Container.php",
                "<?php\nnamespace App;\nclass Container {\n    /**\n     * @template T\n     * @param class-string<T> $abstract\n     * @return T\n     */\n    public function make(string $abstract): mixed { return new $abstract(); }\n}\n",
            ),
        ],
    );

    backend.update_ast(
        "file:///generator.php",
        "<?php\nfinal class Generator {\n    public function current(): mixed { return null; }\n}\n",
    );

    let uri = "file:///make.php";
    let text = r#"<?php
namespace Tests;

use App\Container;
use Faker\Generator;

final class OrderTest {
    public function run(Container $app): void {
        $faker = $app->make(Generator::class);
        $faker->randomFloat();
    }
}
"#;

    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A narrowing target that is already resolved (an `@phpstan-assert` type,
/// the classes of an `in_array` haystack, the class a dynamic `instanceof`
/// reads off a value) must not go through the file's imports a second
/// time: `\Node` resolved to the global class stays the global class even
/// though the file imports a `Lib\Node` of the same short name.
#[test]
fn resolved_narrowing_target_is_not_resolved_again_through_imports() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Node { public function globalOnly(): void {} }
}

namespace Lib {
    class Node {}
}

namespace App {
    use Lib\Node;

    /**
     * @template T of object
     * @param class-string<T> $class
     * @phpstan-assert T $x
     */
    function assertInstance(string $class, mixed $x): void {}

    function run(mixed $v, mixed $w, mixed $y, \Node $n): void {
        assertInstance(\Node::class, $v);
        $v->globalOnly();
        if (in_array($w, [new \Node()], true)) {
            $w->globalOnly();
        }
        if ($y instanceof $n) {
            $y->globalOnly();
        }
        if ($y instanceof \Node) {
            $y->globalOnly();
        }
        if (is_a($y, \Node::class)) {
            $y->globalOnly();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every narrowing names the global Node, got: {diags:?}",
    );
}

/// A class an `instanceof` names as written resolves through the file's
/// imports, and the else branch excludes that same class.
#[test]
fn written_instanceof_target_resolves_through_imports() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Node {}
}

namespace Lib {
    class Node { public function libOnly(): void {} }
    class Other { public function otherOnly(): void {} }
}

namespace App {
    use Lib\Node;
    use Lib\Other;

    /** @param list<object> $items */
    function run(mixed $v, Node|Other $u, object $o, array $items): void {
        if ($v instanceof Node) {
            $v->libOnly();
        }
        if (get_class($v) === Node::class) {
            $v->libOnly();
        }
        $isNode = $v instanceof Node;
        if ($isNode) {
            $v->libOnly();
        }
        $r = match ($o::class) {
            Node::class => $o->libOnly(),
            default => null,
        };
        foreach (array_filter($items, fn ($i) => $i instanceof Node) as $item) {
            $item->libOnly();
        }
        if ($u instanceof Node) {
            return;
        }
        $u->otherOnly();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every check names the imported Lib\\Node, got: {diags:?}",
    );
}

/// An unimported class name written in code or a docblock means the class
/// of the current namespace, never a global class of the same short name.
#[test]
fn unimported_written_name_resolves_in_the_current_namespace() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Foo extends \Exception { public function globalOnly(): void {} }
}

namespace App {
    class Foo extends \Exception { public function appOnly(): void {} }

    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    function make(string $class): object { return new $class(); }

    function run(mixed $v, object $o): void {
        try {
        } catch (Foo $e) {
            $e->appOnly();
        }
        $f = fn (Foo $x) => $x->appOnly();
        $g = function (Foo $x): void { $x->appOnly(); };
        $h = fn (): Foo => new Foo();
        $h()->appOnly();
        if (is_a($v, Foo::class)) {
            $v->appOnly();
        }
        if (get_class($o) === Foo::class) {
            $o->appOnly();
        }
        $r = match ($o::class) {
            Foo::class => $o->appOnly(),
            default => null,
        };
        make(Foo::class)->appOnly();
        /** @var Foo $d */
        $d = $v;
        $d->appOnly();
    }
}

namespace {
    function runGlobal(mixed $v): void {
        try {
        } catch (Foo $e) {
            $e->globalOnly();
        }
        $f = fn (Foo $x) => $x->globalOnly();
        /** @var Foo $d */
        $d = $v;
        $d->globalOnly();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every name resolves in its own namespace, got: {diags:?}",
    );
}

/// An imported global class is the one an unqualified name means, even
/// when the current namespace declares a class of the same short name in
/// another file.
#[test]
fn imported_global_class_wins_over_the_current_namespace() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///app_foo.php",
        "<?php\nnamespace App;\nclass Foo extends \\Exception { public function appOnly(): void {} }\n",
    );
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Foo extends \Exception { public function globalOnly(): void {} }
}

namespace App {
    use Foo;

    function run(mixed $v): void {
        try {
        } catch (Foo $e) {
            $e->globalOnly();
        }
        $f = fn (Foo $x) => $x->globalOnly();
        /** @var Foo $d */
        $d = $v;
        $d->globalOnly();
        if (is_a($v, Foo::class)) {
            $v->globalOnly();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every name resolves through the import, got: {diags:?}",
    );
}

/// A class name in code with no class in the current namespace names
/// nothing: it does not fall back to a global class of the same short name.
#[test]
fn unimported_code_name_does_not_fall_back_to_a_global_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Bar extends \Exception { public function globalOnly(): void {} }
}

namespace App {
    function take(): void {
        try {
        } catch (Bar $b) {
            $b->globalOnly();
        }
        $f = fn (Bar $x) => $x->globalOnly();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 2, "got: {diags:?}");
    assert!(
        diags
            .iter()
            .all(|d| message_text(&d.message)
                .contains("because type App\\Bar could not be resolved")),
        "`Bar` names the missing App\\Bar, got: {diags:?}",
    );
}

/// An omitted argument whose default is `self::CONSTANT` decides a
/// conditional return against the declaring interface, even when the call
/// sits in another namespace: the rewritten `self` is read there as the
/// fully qualified interface, not relative to the caller's namespace.
#[test]
fn omitted_self_constant_default_decides_return_from_another_namespace() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///psr.php",
        r#"<?php
namespace Psr\Container;

interface ContainerInterface
{
    /** @return mixed */
    public function get(string $id);
}
"#,
    );
    backend.update_ast(
        "file:///di.php",
        r#"<?php
namespace Vendor\Di;

use Psr\Container\ContainerInterface as PsrContainerInterface;

interface ContainerInterface extends PsrContainerInterface
{
    public const EXCEPTION_ON_INVALID_REFERENCE = 1;
    public const NULL_ON_INVALID_REFERENCE = 2;

    /**
     * @template C of object
     * @template B of self::*_REFERENCE
     * @param string|class-string<C> $id
     * @param B $invalidBehavior
     * @return ($id is class-string<C> ? (B is 0|1 ? C|object : C|object|null) : (B is 0|1 ? object : object|null))
     */
    public function get(string $id, int $invalidBehavior = self::EXCEPTION_ON_INVALID_REFERENCE): ?object;
}
"#,
    );
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App\Tests;

use Vendor\Di\ContainerInterface;

class Svc
{
    public function run(): void {}
}

class Consumer
{
    public function test(ContainerInterface $c): void
    {
        $svc = $c->get(Svc::class);
        $svc->run();
        $svc->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missing(")),
        "`get(Svc::class)` must resolve to `Svc`, got: {diags:?}",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::run(")),
        "`run()` exists on `Svc`, got: {diags:?}",
    );
}

/// A conditional return whose then-branch is itself a conditional on a
/// template bound by an omitted argument resolves the same whether the call
/// is assigned first or chained on directly.
#[test]
fn nested_template_conditional_resolves_on_chained_call() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class Svc
{
    public const MODE = 1;
    public function run(): void {}
}

interface ContainerInterface
{
    /**
     * @template C of object
     * @template B of int
     * @param string|class-string<C> $id
     * @param B $invalidBehavior
     * @return ($id is class-string<C> ? (B is 0|1 ? C : C|null) : object)
     */
    public function get(string $id, int $invalidBehavior = 1): ?object;

    /**
     * @template C of object
     * @template B of int
     * @param string|class-string<C> $id
     * @param B $invalidBehavior
     * @return ($id is class-string<C> ? (B is 0|1 ? C : C|null) : object)
     */
    public function getConst(string $id, int $invalidBehavior = Svc::MODE): ?object;
}

function run(ContainerInterface $c): void {
    $c->get(Svc::class)->run();
    $c->get(Svc::class)->missingLiteral();
    $c->getConst(Svc::class)->missingConst();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    for name in ["missingLiteral", "missingConst"] {
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains(&format!("::{name}"))),
            "the chained call must resolve to `Svc` and report `{name}`, got: {diags:?}",
        );
    }
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::run(")),
        "`run()` exists on `Svc`, got: {diags:?}",
    );
}

/// An omitted `Foo::class` default binds a template to the class the
/// declaring file names, whether `Foo` is imported there or lives in its
/// namespace, and whatever namespace the call sits in.
#[test]
fn omitted_class_default_binds_template_from_another_namespace() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///factory.php",
        r#"<?php
namespace Lib;

use Other\Imported;

class Svc { public function run(): void {} }

class Factory
{
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function make(string $class = Svc::class): object { return new $class(); }

    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function imported(string $class = Imported::class): object { return new $class(); }
}
"#,
    );
    backend.update_ast(
        "file:///imported.php",
        "<?php\nnamespace Other;\nclass Imported { public function importedOnly(): void {} }\n",
    );
    backend.update_ast(
        "file:///helpers.php",
        r#"<?php
use Lib\Svc;

/**
 * @template T of object
 * @param class-string<T> $class
 * @return T
 */
function make_svc(string $class = Svc::class): object { return new $class(); }
"#,
    );
    let uri = "file:///run.php";
    let text = r#"<?php
namespace App;

function run(\Lib\Factory $f): void {
    $f->make()->run();
    $f->make()->missing();
    $f->imported()->importedOnly();
    make_svc()->run();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("::missing(")
            && message_text(&diags[0].message).contains("Lib\\Svc"),
        "`make()` must resolve to `Lib\\Svc`, got: {diags:?}",
    );
}

/// An omitted `self::class` or `parent::class` default binds a template to
/// the declaring class or its parent, not to the class the call is written
/// in.
#[test]
fn omitted_self_class_default_binds_template_to_declaring_class() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///factory.php",
        r#"<?php
namespace Lib;

class Base
{
    public function baseOnly(): void {}
}

class Factory extends Base
{
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function make(string $class = self::class): object { return new $class(); }

    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function makeParent(string $class = parent::class): object { return new $class(); }

    public function libOnly(): void {}
}
"#,
    );
    let uri = "file:///run.php";
    let text = r#"<?php
namespace App;

class Base {}

class Consumer extends Base
{
    public function run(\Lib\Factory $f): void
    {
        $f->make()->libOnly();
        $f->make()->missing();
        $f->makeParent()->baseOnly();
        $f->makeParent()->missingOnParent();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(diags.len(), 2, "got: {diags:?}");
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("Lib\\Factory")),
        "`make()` must resolve to `Lib\\Factory`, got: {diags:?}",
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missingOnParent(")
                && message_text(&d.message).contains("Lib\\Base")),
        "`makeParent()` must resolve to `Lib\\Base`, got: {diags:?}",
    );
}

/// `new parent()` and `parent::class` name the parent the `extends` clause
/// resolved, a global class here, not the namespace's class of the same
/// short name.
#[test]
fn parent_keyword_names_global_parent_next_to_same_named_namespace_class() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///base.php",
        "<?php\nclass Base { public function baseOnly(): void {} }\n",
    );
    let uri = "file:///child.php";
    let text = r#"<?php
namespace App;

class Base { public function appOnly(): void {} }

class Child extends \Base
{
    public function run(): void
    {
        $p = new parent();
        $p->baseOnly();
        $p->missingOnNew();
        $c = parent::class;
        $o = new $c();
        $o->baseOnly();
        $o->missingOnClassString();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::baseOnly(")),
        "`parent` is the global `Base`, got: {diags:?}",
    );
    for missing in ["::missingOnNew(", "::missingOnClassString("] {
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains(missing)
                    && !message_text(&d.message).contains("App\\Base")),
            "{missing} must be flagged on the global `Base`, got: {diags:?}",
        );
    }
}

/// A promoted constructor parameter with an inline `@var` that does not
/// narrow its native hint keeps the hint, read through the file's imports.
#[test]
fn promoted_param_with_wider_inline_var_keeps_imported_native_hint() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///money.php",
        "<?php\nnamespace Lib;\nclass Money { public function amount(): int { return 0; } }\n",
    );
    let uri = "file:///promoted.php";
    let text = r#"<?php
namespace App;

use Lib\Money;

class Wallet
{
    public function __construct(/** @var object */ private Money $money)
    {
        $money->amount();
        $money->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$amount")),
        "`$money` is `Lib\\Money`, got: {diags:?}",
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("Lib\\Money")),
        "`missing()` must be flagged on `Lib\\Money`, got: {diags:?}",
    );
}

/// Import aliases are case-insensitive, like class names: `use Lib\Money;`
/// answers to `money` too.
#[test]
fn import_alias_matches_case_insensitively() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///money.php",
        "<?php\nnamespace Lib;\nclass Money { public function amount(): int { return 0; } }\n",
    );
    let uri = "file:///use.php";
    let text = r#"<?php
namespace App;

use Lib\Money;

class Wallet
{
    public function run(): void
    {
        $m = new money();
        $m->amount();
        $m->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::$amount")),
        "`money` is the imported `Lib\\Money`, got: {diags:?}",
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("Lib\\Money")),
        "`missing()` must be flagged on `Lib\\Money`, got: {diags:?}",
    );
}

/// Inside the body, a parameter whose docblock class does not narrow the
/// native class holds the native class, as its callers see it.
#[test]
fn param_docblock_class_not_narrowing_native_class_leaves_body_the_native_class() {
    let backend = create_test_backend();
    let php = r#"<?php
namespace App;

class Base { public function baseOnly(): void {} }
class Other { public function otherOnly(): void {} }

class Service {
    public function __construct(
        /** @var Other */
        public Base $promoted,
    ) {
        $promoted->baseOnly();
    }

    /** @param Other $b */
    public function handle(Base $b): void {
        $b->baseOnly();
    }
}

/** @param Other $b */
function handle(Base $b): void {
    $b->baseOnly();
}

/** @param Other $b */
$closure = function (Base $b): void {
    $b->baseOnly();
};
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", php);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A parameter whose docblock names a subclass of the native class, or a
/// template, keeps that type inside the body.
#[test]
fn param_docblock_subclass_or_template_still_refines_body() {
    let backend = create_test_backend();
    let php = r#"<?php
namespace App;

class Base {}
class Sub extends Base { public function subOnly(): void {} }

/** @template T of Sub */
class Service {
    /** @param Sub $b */
    public function handle(Base $b): void {
        $b->subOnly();
    }

    /** @param T $b */
    public function bound(Base $b): void {
        $b->subOnly();
    }
}

/**
 * @template U of Sub
 * @param U $b
 */
function handle(Base $b): void {
    $b->subOnly();
}
"#;
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", php);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A short name shared by classes in several namespace blocks of one file
/// resolves to the class the file imports, not the first block's class.
#[test]
fn imported_short_name_shared_across_namespace_blocks() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Lib {
    class Node extends \Exception { public function libOnly(): void {} }
    function make(): Node { return new Node(); }
}

namespace Other {
    class Node extends \Exception { public function otherOnly(): void {} }
    function make(): Node { return new Node(); }
}

namespace App {
    use Other\Node;

    final class Runner {
        public function run(object $o): void {
            if ($o instanceof Node) {
                $o->otherOnly();
            }
            try {
                $this->run($o);
            } catch (Node $e) {
                $e->otherOnly();
            }
            $n = \Other\make();
            $n->otherOnly();
        }
    }

    function run(object $o): void {
        if ($o instanceof Node) {
            $o->otherOnly();
        }
        try {
            run($o);
        } catch (Node $e) {
            $e->otherOnly();
        }
        $n = \Other\make();
        $n->otherOnly();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every Node is Other\\Node, got: {diags:?}"
    );
}

/// A resolved global name stays the global class inside a namespace that
/// declares a class of the same short name.
#[test]
fn resolved_global_name_beside_same_named_namespace_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Node extends \Exception { public function globalOnly(): void {} }
}

namespace App {
    class Node { public function appOnly(): void {} }

    final class Runner {
        public \Node $prop;

        public function hint(\Node $n): void {
            $n->globalOnly();
            $this->prop->globalOnly();
        }

        public function narrow(object $o): void {
            if ($o instanceof \Node) {
                $o->globalOnly();
            }
            try {
                $this->narrow($o);
            } catch (\Node $e) {
                $e->globalOnly();
            }
        }

        /** @return \Node */
        public function doc() { return new \Node(); }

        public function viaDoc(): void {
            $this->doc()->globalOnly();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "every \\Node is the global class, got: {diags:?}"
    );
}

/// A generic class named without its type arguments has them erased to
/// their bounds, so a variable assigned from one of its methods holds
/// `mixed` rather than the template parameter's name.
#[test]
fn bare_generic_receiver_erases_template_return() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

function run(\Iterator $it): bool {
    $cur = $it->current();
    return $cur->isDir();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A `FilterIterator` subclass reads its inner iterator's elements as the
/// type its `@extends` tag gives, even when the subclass shares the short
/// name `Iterator` with the global interface.
#[test]
fn filter_iterator_inner_iterator_keeps_element_type() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

use FilterIterator;
use SplFileInfo;

/**
 * @extends FilterIterator<int, SplFileInfo, \Iterator<int, SplFileInfo>>
 */
class Iterator extends FilterIterator
{
    public function accept(): bool
    {
        $cur = $this->getInnerIterator()->current();
        $cur->isDir();
        return $this->getInnerIterator()->current()->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        ["Method SplFileInfo::missing() not found"],
        "the inner iterator yields SplFileInfo",
    );
}

/// Outside any class, a class named in code inside a namespace still never
/// falls back to a global class of the same short name.
#[test]
fn top_level_code_does_not_fall_back_to_global_class() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///base.php",
        "<?php\nclass Base { public static function make(): static { return new static(); } }\n",
    );
    let uri = "file:///top.php";
    let text = r#"<?php
namespace App;

function run(): void {
    Base::missingInFunction();
    $b = new Base();
    $b->missingOnInstance();
}

Base::missingAtTopLevel();
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("'missing")
                && !message_text(&d.message).contains("App\\Base")),
        "`Base` names `App\\Base`, not the global `Base`, got: {diags:?}",
    );
}

/// After an `instanceof` branch with no `else`, the variable is back to
/// the `object` it was declared as.  The class the branch narrowed to
/// must not stay behind as an alternative the member check reads.
#[test]
fn instanceof_branch_on_object_does_not_leave_class_behind() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class Node { public function nodeOnly(): void {} }

function run(object $o): void {
    if ($o instanceof Node) {
        $o->nodeOnly();
    }
    $o->anything();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "No diagnostic expected on `object` after the branch, got: {:?}",
        diags
    );
}

/// The narrowed class only goes away when the other path carries
/// `object`: a sibling class does not cover it.
#[test]
fn instanceof_branch_on_interface_still_checks_both_classes() {
    let backend = create_test_backend();
    // A member only a subtype declares is reported only with this on.
    let mut cfg = backend.config();
    cfg.diagnostics.subtype_members = Some(true);
    backend.set_config(cfg);
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

interface Shape {}
class Node implements Shape { public function nodeOnly(): void {} }

function run(Shape $o): void {
    if ($o instanceof Node) {
        $o->nodeOnly();
    }
    $o->nodeOnly();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert_eq!(
        diags.len(),
        1,
        "Expected only the post-branch access on `Shape` to be flagged, got: {:?}",
        diags
    );
}

/// A docblock name that no class in the namespace answers to is read in
/// the namespace, not as the global class of the same short name, even
/// when another class of the file declares a template of that name.
#[test]
fn template_of_another_class_does_not_make_a_name_global() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    class Node {}
}

namespace App {
    /** @template Node */
    class Box {}

    class Walker {
        public function run(): void {
            /** @var Node $n */
            $n = make();
            $n->missing();
        }
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")
                && message_text(&d.message).contains(r"App\Node")),
        "`Node` is `App\\Node`, not the global class, got: {diags:?}"
    );
}

/// Only the method that carries `#[Scope]` is a query scope.  A method
/// written next to one takes its `Builder` parameter as declared, the same
/// way hover reads it.
#[cfg(feature = "laravel")]
#[test]
fn scope_attribute_on_a_neighbouring_method_does_not_bind_the_builder() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace Illuminate\Database\Eloquent\Attributes;

#[\Attribute]
class Scope {}

namespace Illuminate\Database\Eloquent;

class Model {}

/** @template TModel of Model */
class Builder {
    /** @return TModel */
    public function first() {}
}

namespace App;

use Illuminate\Database\Eloquent\Attributes\Scope;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;

class Post extends Model {
    #[Scope]
    protected function published(Builder $query): void {
        $query->first()->title();
    }

    public function helper(Builder $query): void {
        $query->first()->title();
    }
}
"#;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let messages: Vec<String> = diags
        .iter()
        .map(|d| format!("{}: {}", d.range.start.line, message_text(&d.message)))
        .collect();
    assert_eq!(
        messages,
        [
            "25: Method App\\Post::title() not found",
            "29: Method Illuminate\\Database\\Eloquent\\Model::title() not found",
        ],
    );
}

/// A `global` statement imports the type the file's top-level code gave
/// the variable, in the diagnostic pass as on hover.
#[test]
fn a_global_variable_keeps_its_top_level_type() {
    let backend = create_test_backend();
    let uri = "file:///globals.php";
    let text = r#"<?php
class Bag { public function all(): array { return []; } }
/** @var Bag $errors */
$errors = new Bag();
function render(): void {
    global $errors;
    $errors->all();
    $errors->missing();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("::all(")),
        "`$errors` is `Bag`, got: {diags:?}",
    );
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("Bag")),
        "`missing()` must be flagged on `Bag`, got: {diags:?}",
    );
}

/// A `@param object` is wider than the class the parameter's hint names,
/// so the hint is what the parameter holds.
#[test]
fn a_wider_object_param_tag_keeps_the_class_hint() {
    let backend = create_test_backend();
    let uri = "file:///wider_param.php";
    let text = r#"<?php
class Money { public function amount(): int { return 0; } }
class Wallet
{
    /** @param object $money */
    public function add(Money $money): void
    {
        $money->amount();
        $money->missing();
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("Money")),
        "`missing()` must be flagged on `Money`, got: {diags:?}",
    );
}

/// Invoking an array callable calls the method it names, so the result has
/// that method's return type.
#[test]
fn invoking_an_array_callable_returns_the_method_return_type() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo {
    public function find(): User { return new User(); }
    public static function make(): User { return new User(); }
}

function f(Repo $r): void {
    $find = [$r, 'find'];
    $find()->name();
    $lookup = [$r, 'find'];
    $lookup()->missing();
    $make = [Repo::class, 'make'];
    $make()->missing();
    $named = ['Repo', 'make'];
    $named()->name();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| d.range.start.line == 9 || d.range.start.line == 15),
        "`$find()` and `$named()` should resolve to User, got: {diags:?}",
    );
    for line in [11, 13] {
        assert!(
            diags
                .iter()
                .any(|d| d.range.start.line == line
                    && message_text(&d.message).contains("::missing(")),
            "`missing()` on line {line} must be flagged on User, got: {diags:?}",
        );
    }
}

/// `call_user_func()` returns what calling its callback does.
#[test]
fn call_user_func_returns_what_the_callback_returns() {
    let backend = create_test_backend();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo { public function find(): User { return new User(); } }

function f(Repo $r): void {
    $user = call_user_func([$r, 'find']);
    $user->missing();
    call_user_func([$r, 'find'])->missing();
    call_user_func_array(fn(): User => new User(), [])->missing();
    call_user_func([$r, 'find'])->name();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| d.range.start.line == 9 && message_text(&d.message).contains("::name(")),
        "`call_user_func([$r, 'find'])` should resolve to User, got: {diags:?}",
    );
    for line in [6, 7, 8] {
        assert!(
            diags
                .iter()
                .any(|d| d.range.start.line == line
                    && message_text(&d.message).contains("::missing(")),
            "`missing()` on line {line} must be flagged on User, got: {diags:?}",
        );
    }
}

/// A callback passed as a named argument, in any position, is the one
/// `call_user_func()` and `Closure::fromCallable()` invoke.
#[test]
fn callback_passed_by_name_is_invoked() {
    let backend = create_test_backend_with_closure_stub();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo { public function find(): User { return new User(); } }

function f(Repo $r): void {
    call_user_func(callback: [$r, 'find'])->missing();
    call_user_func_array(args: [], callback: [$r, 'find'])->missing();
    \Closure::fromCallable(callback: [$r, 'find'])()->missing();
    $user = call_user_func(callback: [$r, 'find']);
    $user->missing();
    $c = \Closure::fromCallable(callback: [$r, 'find']);
    $c()->missing();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    for line in [5, 6, 7, 9, 11] {
        assert!(
            diags.iter().any(|d| d.range.start.line == line
                && message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("User")),
            "`missing()` on line {line} must be flagged on User, got: {diags:?}",
        );
    }
}

/// A class named by a string in an array callable is resolved at runtime,
/// so it is fully qualified: the file's namespace does not apply to it,
/// while `Repo::class` follows the namespace as written code does.
#[test]
fn array_callable_class_string_is_fully_qualified() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace {
    final class Global_ { public function g(): void {} }
    final class Repo { public static function make(): Global_ { return new Global_(); } }
}
namespace App {
    final class Local { public function l(): void {} }
    final class Repo { public static function make(): Local { return new Local(); } }

    function f(): void {
        $global = ['Repo', 'make'];
        $global()->l();
        $local = [Repo::class, 'make'];
        $local()->g();
    }
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        diags
            .iter()
            .any(|d| d.range.start.line == 11 && message_text(&d.message).contains("Global_")),
        "`['Repo', 'make']()` calls the global Repo, got: {diags:?}",
    );
    assert!(
        diags
            .iter()
            .any(|d| d.range.start.line == 13 && message_text(&d.message).contains("Local")),
        "`[Repo::class, 'make']()` calls App\\Repo, got: {diags:?}",
    );
}

/// Invoking an expression that makes a closure, without assigning it first,
/// yields what the closure returns.
#[test]
fn member_access_on_a_closure_invoked_in_place() {
    let backend = create_test_backend_with_closure_stub();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo { public function find(): User { return new User(); } }

function f(Repo $r): void {
    $r->find(...)()->name();
    (fn(): User => new User())()->name();
    \Closure::fromCallable([$r, 'find'])()->name();
    (function (): User { return new User(); })()->name();
    (static fn() => $r->find())()->name();
    $r->find(...)()->missing();
    (fn(): User => new User())()->missing();
    \Closure::fromCallable([$r, 'find'])()->missing();
    (function (): User { return new User(); })()->missing();
    (static fn() => $r->find())()->missing();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags.iter().any(|d| (5..=9).contains(&d.range.start.line)),
        "each invoked closure should resolve to User, got: {diags:?}",
    );
    for line in 10..=14 {
        assert!(
            diags.iter().any(|d| d.range.start.line == line
                && message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("User")),
            "`missing()` on line {line} must be flagged on User, got: {diags:?}",
        );
    }
}

/// `Closure::fromCallable()` only makes a closure from the builtin
/// `Closure`; a namespaced class of the same short name is its own class.
#[test]
fn from_callable_on_a_namespaced_closure_class_is_not_the_builtin() {
    let backend = create_test_backend_with_closure_stub();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
final class User { public function name(): string { return ''; } }
final class Repo { public function find(): User { return new User(); } }
final class Other { public function other(): void {} }
final class Closure {
    public static function fromCallable(mixed $c): Invoker { return new Invoker(); }
}
final class Invoker { public function __invoke(): Other { return new Other(); } }

function f(Repo $r): void {
    Closure::fromCallable([$r, 'find'])()->name();
    \Closure::fromCallable([$r, 'find'])()->name();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        diags
            .iter()
            .any(|d| d.range.start.line == 11 && message_text(&d.message).contains("App\\Other")),
        "`App\\Closure::fromCallable()` returns an Invoker, got: {diags:?}",
    );
    assert!(
        !diags.iter().any(|d| d.range.start.line == 12),
        "`\\Closure::fromCallable()` calls `$r->find()`, got: {diags:?}",
    );
}

/// Invoking a partial application where it is made calls the wrapped
/// method with the placeholders filled by the call's arguments.
#[test]
fn member_access_on_a_partial_application_invoked_in_place() {
    let backend = create_test_backend_with_closure_stub();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo {
    public function find(int $id, int $tenant): User { return new User(); }
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function make(int $id, string $class): object { return new $class(); }
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public static function build(string $class, int ...$ids): object { return new $class(); }
}

function f(Repo $r): void {
    $r->find(?, 1)(5)->name();
    $r->make(?, User::class)(5)->name();
    $r->make(1, ?)(User::class)->name();
    $r->make(class: ?, id: 1)(User::class)->name();
    Repo::build(?, ...)(User::class, 1, 2)->name();
    $u = $r->make(1, ?)(User::class);
    $u->name();
    $r->find(?, 1)(5)->missing();
    $r->make(1, ?)(User::class)->missing();
    $u->missing();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| (19..=25).contains(&d.range.start.line)),
        "each invoked partial application should resolve to User, got: {diags:?}",
    );
    for line in 26..=28 {
        assert!(
            diags.iter().any(|d| d.range.start.line == line
                && message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("User")),
            "`missing()` on line {line} must be flagged on User, got: {diags:?}",
        );
    }
}

/// A partial application held in a variable takes only the parameters its
/// placeholders leave open, and calling it passes the bound values on.
#[test]
fn partial_application_held_in_a_variable() {
    let backend = create_test_backend_with_closure_stub();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        cfg.diagnostics.extra_arguments = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
final class User { public function name(): string { return ''; } }
final class Repo {
    public function find(int $id, int $tenant): User { return new User(); }
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function make(int $id, string $class): object { return new $class(); }
}

function f(Repo $r): void {
    $c = $r->make(1, ?);
    $c(User::class)->name();
    $d = $r->find(?, 1);
    $d(5)->name();
    $e = $r->make(class: ?, id: 1);
    $e(User::class)->name();
    $g = $r->find(...);
    $g(5, 1)->name();
    $c(User::class)->missing();
    $d(5)->missing();
    $d();
    $d(5, 1);
    $d('x');
    $u = $c(User::class);
    $u->name();
    $u->missing();
    $c = fn (int $id) => $r;
    $c(1)->find(1, 2);
    $h = $r->make(...);
    $h(1, User::class)->missing();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        !diags
            .iter()
            .any(|d| (14..=20).contains(&d.range.start.line)),
        "each call through a held partial application should check and resolve, got: {diags:?}",
    );
    for line in 21..=22 {
        assert!(
            diags.iter().any(|d| d.range.start.line == line
                && message_text(&d.message).contains("::missing(")
                && message_text(&d.message).contains("User")),
            "`missing()` on line {line} must be flagged on User, got: {diags:?}",
        );
    }
    for line in 23..=25 {
        assert!(
            diags.iter().any(|d| d.range.start.line == line),
            "the call on line {line} does not fit the remaining parameter, got: {diags:?}",
        );
    }
    assert!(
        diags
            .iter()
            .any(|d| d.range.start.line == 28 && message_text(&d.message).contains("User::")),
        "`$u` holds the User the call returns, got: {diags:?}",
    );
    assert!(
        !diags
            .iter()
            .any(|d| matches!(d.range.start.line, 26 | 27 | 30)),
        "a reassigned `$c` is checked against its new value, got: {diags:?}",
    );
    assert!(
        diags.iter().any(|d| d.range.start.line == 32
            && message_text(&d.message).contains("::missing(")
            && message_text(&d.message).contains("User")),
        "a first-class callable binds the template from the call, got: {diags:?}",
    );
}

/// A free function with no return type has it read off its body, as a
/// method does, so a member it does not have is still flagged.
#[tokio::test]
async fn untyped_function_return_type_is_inferred_from_body() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;

class User { public function name(): string { return ''; } }

function makeUser() { return new User(); }
function wrapped() { return makeUser(); }

function f(): void {
    makeUser()->name();
    wrapped()->name();
    \App\makeUser()->name();
    makeUser()->missing();
}
"#;
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    // Opened as the editor would, so the function's body can be read back.
    open_php_str(&backend, uri, text).await;
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(messages[0].contains("::missing("), "{messages:?}");
}

#[test]
fn native_parameter_hint_names_its_own_namespace_class_before_a_global_one() {
    let backend = create_test_backend();
    backend.update_ast("file:///global_event.php", "<?php\nclass Event {}\n");
    backend.update_ast(
        "file:///scheduling/Event.php",
        r#"<?php
namespace App\Scheduling;

class Event {
    public string $command = '';

    public function mutexName(): string { return ''; }
}
"#,
    );
    let php = r#"<?php
namespace App\Scheduling;

class CommandBuilder {
    public function build(Event $event): string {
        $closure = fn (Event $inner): string => $inner->mutexName();

        return $event->command . $event->mutexName() . $closure($event);
    }
}
"#;
    backend.update_ast("file:///scheduling/CommandBuilder.php", php);

    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(
        "file:///scheduling/CommandBuilder.php",
        php,
        &mut diags,
    );
    let unknown: Vec<_> = diags
        .iter()
        .filter(|d| d.code == Some(Code::String("unknown_member".to_string())))
        .map(|d| message_text(&d.message))
        .collect();
    assert!(
        unknown.is_empty(),
        "`Event` inside `namespace App\\Scheduling` is `App\\Scheduling\\Event`, \
         not the global `Event`: {unknown:?}"
    );
}

#[test]
fn param_docblock_and_hook_value_name_their_own_namespace_class_before_a_global_one() {
    let backend = create_test_backend();
    backend.update_ast("file:///global_event.php", "<?php\nclass Event {}\n");
    backend.update_ast(
        "file:///scheduling/Event.php",
        "<?php\nnamespace App\\Scheduling;\n\nclass Event {\n    public function mutexName(): string { return ''; }\n}\n",
    );
    let php = r#"<?php
namespace App\Scheduling;

class CommandBuilder {
    public Event $prop {
        set { $value->mutexName(); $this->prop = $value; }
    }

    /** @param Event $event */
    public function build($event): string {
        return $event->mutexName();
    }
}
"#;
    backend.update_ast("file:///scheduling/CommandBuilder.php", php);

    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics(
        "file:///scheduling/CommandBuilder.php",
        php,
        &mut diags,
    );
    let unknown: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        unknown.is_empty(),
        "`Event` inside `namespace App\\Scheduling` is `App\\Scheduling\\Event`, \
         not the global `Event`: {unknown:?}"
    );
}

#[test]
fn docblock_return_naming_a_namespace_class_refines_a_same_named_global_hint() {
    let backend = create_test_backend_with_full_stubs();
    backend.update_ast(
        "file:///adapter/ReflectionProperty.php",
        r#"<?php
namespace Lib\Adapter;

final class ReflectionProperty extends \ReflectionProperty
{
    public function adapterOnly(): string { return ''; }
}
"#,
    );
    backend.update_ast(
        "file:///adapter/ReflectionClass.php",
        r#"<?php
namespace Lib\Adapter;

use ReflectionClass as CoreReflectionClass;

/** @template-extends CoreReflectionClass<object> */
final class ReflectionClass extends CoreReflectionClass
{
    /**
     * @param string $name
     * @return ReflectionProperty
     */
    public function getProperty($name): \ReflectionProperty
    {
        return new ReflectionProperty('a', 'b');
    }
}
"#,
    );
    let php = r#"<?php
namespace App;

use Lib\Adapter\ReflectionClass;

final class Host
{
    public function run(ReflectionClass $class): string
    {
        return $class->getProperty('x')->adapterOnly();
    }
}
"#;
    backend.update_ast("file:///test.php", php);

    let mut diags = Vec::new();
    backend.collect_unknown_member_diagnostics("file:///test.php", php, &mut diags);
    let unknown: Vec<_> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        unknown.is_empty(),
        "`@return ReflectionProperty` inside `Lib\\Adapter` names the adapter \
         subclass, which refines the native `\\ReflectionProperty`: {unknown:?}"
    );
}

/// An override whose native return type merely restates the interface's
/// bound still answers with the interface's method template, so a member
/// access on the call's result reaches the class the argument names.
#[test]
fn override_with_native_return_keeps_the_interface_method_template() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
interface Node {
    /**
     * @template T of Node
     * @param class-string<T> $type
     * @return T|null
     */
    public function first($type): ?self;
}
abstract class Base implements Node {
    public function first($type): ?Node { return null; }
}
final class Leaf extends Base { public function leafOnly(): int { return 1; } }

function f(Base $b): void {
    $v = $b->first(Leaf::class);
    $v->leafOnly();
    $b->first(Leaf::class)->leafOnly();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .all(|d| !message_text(&d.message).contains("leafOnly")),
        "`first(Leaf::class)` returns `Leaf|null` through the override, got: {diags:?}"
    );
}

#[test]
fn param_closure_this_union_diagnostics() {
    let backend = create_test_backend();
    let src = r#"<?php
class FirstContext { public function firstOnly(): void {} }
class SecondContext { public function secondOnly(): void {} }
/** @param-closure-this FirstContext|SecondContext $callback */
function bindContext(\Closure $callback): void {}
bindContext(function () {
    $this->firstOnly();
    $this->secondOnly();
    $this->missing();
});
"#;
    let diagnostics = unknown_member_diagnostics_with_scope_cache(
        &backend,
        "file:///closure_union_diagnostics.php",
        src,
    );
    assert_eq!(diagnostics.len(), 1, "{diagnostics:?}");
    assert!(
        message_text(&diagnostics[0].message).contains("missing"),
        "{diagnostics:?}"
    );
}

#[test]
fn param_closure_this_union_narrowed_diagnostics() {
    let backend = create_test_backend();
    let src = r#"<?php
class FirstContext {
    public function firstOnly(): void {}
    public function run(): void {
        bindContext(function () {
            assert($this instanceof FirstContext);
            $this->firstOnly();
            $this->secondOnly();
        });
    }
}
class SecondContext { public function secondOnly(): void {} }
/** @param-closure-this FirstContext|SecondContext $callback */
function bindContext(\Closure $callback): void {}
bindContext(function () {
    if ($this instanceof FirstContext) { return; }
    $this->secondOnly();
    $this->firstOnly();
});
bindContext(fn() => $this instanceof FirstContext ? $this->firstOnly() : $this->secondOnly());
"#;
    let diagnostics = unknown_member_diagnostics_with_scope_cache(
        &backend,
        "file:///closure_union_narrowed_diagnostics.php",
        src,
    );
    assert_eq!(diagnostics.len(), 2, "{diagnostics:?}");
    assert!(
        diagnostics
            .iter()
            .any(|d| message_text(&d.message).contains("secondOnly")),
        "{diagnostics:?}"
    );
    assert!(
        diagnostics
            .iter()
            .any(|d| message_text(&d.message).contains("firstOnly")),
        "{diagnostics:?}"
    );
}

/// `parent::` forwards late static binding, so a `static` return read
/// through it is the calling class, not the parent that declares it.
#[test]
fn parent_call_returning_static_resolves_to_calling_class() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    /** @return static */
    public static function create() { return new static(); }
    public static function make(): static { return new static(); }
    public function build(): static { return $this; }
}

class Child extends Base {
    public ?string $service = null;

    public static function create() {
        $instance = parent::create();
        $instance->childOnly();
        $instance->service = 'x';
        parent::create()->childOnly();
        $made = parent::make();
        $made->childOnly();
        parent::make()->childOnly();
        return $instance;
    }

    public function build(): static {
        $built = parent::build();
        $built->childOnly();
        parent::build()->childOnly();
        return $built;
    }

    public function childOnly(): void {}
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "Expected no diagnostics, got: {:?}",
        diags
    );
}

/// Positive control: a member the calling class lacks is still flagged.
#[test]
fn parent_call_returning_static_still_flags_missing_member() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
class Base {
    /** @return static */
    public static function create() { return new static(); }
}

class Child extends Base {
    public static function create() {
        $instance = parent::create();
        $instance->missingThing();
        return $instance;
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.iter().any(|d| {
            let m = message_text(&d.message);
            m.contains("missingThing") && m.contains("Child")
        }),
        "Expected missingThing flagged on Child, got: {:?}",
        diags
    );
}

/// A conditional return that tests an array argument picks the same branch
/// for a chained member access as it does for the call on its own.
#[test]
fn chained_call_on_array_argument_conditional_uses_the_matching_branch() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
/** @template T */
class Coll {
    /** @return T|null */
    public function first(): mixed { return null; }
}
class Pen {
    public function write(): void {}
}
class Drawer {
    /**
     * @param  int|list<int>  $id
     * @return ($id is list<int> ? Coll<Pen> : Pen|null)
     */
    public function find(int|array $id): Coll|Pen|null { return null; }
}
function run(Drawer $d): void {
    $d->find([7, 8])->first();
    $ids = [7, 8];
    $d->find($ids)->first();
    $d->find(7)?->write();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected each call to resolve on its matching branch, got: {diags:?}"
    );
}

/// A member of a class whose ancestor cannot be loaded may come from that
/// ancestor.  The missing class is reported as an unknown class; its
/// members are not reported again as unknown members.
#[test]
fn member_of_class_with_unloadable_ancestor_is_not_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class ShapeTest extends \PHPUnit\Framework\TestCase {
    public function go(): void {
        $this->assertTrue(true);
        $this->backupGlobals;
        static::assertSame(1, 1);
    }
}
trait UsesMissing { use \Vendor\MissingTrait; }
class Base { use UsesMissing; }
class Child extends Base {
    public function go(): void { $this->fromTrait(); }
}
class Implementer implements \Vendor\MissingInterface {}
function run(Implementer $i, Child $c): void {
    echo Implementer::SOME_CONSTANT;
    $c->fromTrait();
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags.is_empty(),
        "expected no unknown members on classes with an unloadable ancestor, got: {diags:?}"
    );
}

/// A class whose whole hierarchy loads is still checked.
#[test]
fn member_of_class_with_loaded_ancestors_is_still_flagged() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
interface Named { public function name(): string; }
trait Greets { public function greet(): void {} }
abstract class Base implements Named { use Greets; }
class Child extends Base {
    public function name(): string { return ''; }
    public function go(): void { $this->missing(); }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("missing")),
        "expected missing() to be flagged, got: {diags:?}"
    );
}

/// A static method has no `$this`, but a class declared in its body has
/// one in its own methods, and so does a closure a `@param-closure-this`
/// call binds there.  Members read through either are checked.
#[test]
fn this_inside_static_method_is_checked_where_it_exists() {
    let backend = create_test_backend();
    let uri = "file:///this_in_static_method.php";
    let text = r#"<?php
class Target {
    public function hit(): void {}
}
class Binder {
    /** @param-closure-this Target $fn */
    public static function bind(\Closure $fn): void {}
}
class Factory {
    public static function build(): void {
        $made = new class {
            public function read(): void {
                $this->missingOnAnon();
            }
        };
        Binder::bind(function () {
            $this->hit();
            $this->missingOnTarget();
        });
    }
}
"#;
    let diags = unknown_member_diagnostics(&backend, uri, text);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert!(
        messages.iter().any(|m| m.contains("missingOnAnon")),
        "a method of a class declared in a static method has a `$this`: {messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("missingOnTarget")),
        "a bound closure in a static method has a `$this`: {messages:?}"
    );
    assert!(
        !messages.iter().any(|m| m.contains("'hit'")),
        "`hit` exists on the bound class: {messages:?}"
    );
}

/// An `ArrayAccess` collection built empty can be filled before it is read,
/// so an element of it is not `never`.
#[test]
fn element_of_a_collection_built_empty_is_not_never() {
    let php = r#"<?php
class Node { public function name(): string { return ''; } }
/**
 * @template T of Node
 * @implements ArrayAccess<int, T>
 */
class Nodes implements ArrayAccess
{
    /** @param list<T> $items */
    public function __construct(private array $items) {}
    public function offsetExists(mixed $offset): bool { return true; }
    /** @return T */
    public function offsetGet(mixed $offset): Node { return $this->items[$offset]; }
    public function offsetSet(mixed $offset, mixed $value): void {}
    public function offsetUnset(mixed $offset): void {}
}
function run(int $i): void
{
    $nodes = new Nodes([]);
    $nodes[0]->name();
    $nodes[$i]->name();
}
"#;
    let backend = create_test_backend();
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", php);
    assert!(diags.is_empty(), "{diags:#?}");
}

/// A variable holding `from()` or `tryFrom()` of a known backing value is
/// the matching case of the enum, with the enum's members.
#[test]
fn enum_from_known_value_held_by_variable_has_members() {
    let backend = create_test_backend_with_full_stubs();
    {
        let mut cfg = backend.config();
        cfg.diagnostics.unresolved_member_access = Some(true);
        backend.set_config(cfg);
    }
    let uri = "file:///test.php";
    let text = r#"<?php
enum Suit: string {
    case Hearts = 'h';
    case Spades = 's';
    public function label(): string { return $this->name; }
}
enum Rank: int {
    case Ace = 1;
    case King = 13;
    public function points(): int { return $this->value; }
}
/** @param 'h'|'s' $either */
function f(string $either): void {
    $a = Suit::from('h');
    $a->label();
    $b = Suit::from($either);
    $b->label();
    $c = Suit::tryFrom('s');
    $c->label();
    $d = Rank::from(13);
    $d->points();
}
"#;
    backend.update_ast(uri, text);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, text, &mut diags);
    assert!(
        diags.is_empty(),
        "from()/tryFrom() of a known value should keep the enum's members, got: {diags:?}",
    );
}

/// PHPUnit looks a coverage target up by reflection, so `__callStatic` does
/// not stand in for a method that is not there, with or without the `()`.
#[test]
fn coverage_target_is_not_answered_by_a_magic_method() {
    let backend = create_test_backend();
    let uri = "file:///covers_magic.php";
    let text = r#"<?php
class Gateway {
    private function send(): void {}
    public static function __callStatic(string $name, array $arguments): mixed { return null; }
}
/**
 * @covers Gateway::send()
 * @covers Gateway::missing()
 * @covers Gateway::missing
 */
class GatewayTest {}
"#;
    let lines: Vec<u32> = unknown_member_diagnostics(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, [7, 8]);
}

/// An access after a write to a property is checked against what was
/// written, also when the same access was made before the write, and a call
/// that may write the property puts its declared type back.
#[test]
fn reassigned_property_is_checked_against_its_new_type() {
    let backend = create_test_backend();
    let uri = "file:///reassigned_property.php";
    let text = r#"<?php
final class A { public function a(): void {} }
final class B { public function b(): void {} }
final class K {
    public A|B $v;
    public K $k;
    /** @var array<string, A|B> */
    public array $rows;
    public function swap(): void { $this->v = new B(); }
    public function own(): void {
        $this->v->b();
        $this->v = new A();
        $this->v->b(); // reported
        $this->swap();
        $this->v->b();
    }
    public function other(K $x): void {
        $x->v->b();
        $x->v = new A();
        $x->v->b(); // reported
    }
    public function nested(): void {
        $this->k->v->b();
        $this->k->v = new A();
        $this->k->v->b(); // reported
    }
    public function element(): void {
        $this->rows['x']->b();
        $this->rows['x'] = new A();
        $this->rows['x']->b(); // reported
    }
    /**
     * @template T of object
     * @param T $x
     * @return T
     */
    public function pick(object $x): object { return $x; }
    public function argument(): void {
        $x = new B();
        $this->pick($x)->b();
        $x = new A();
        $this->pick($x)->b(); // reported
    }
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// A member of a static property is looked up on what the property was
/// checked or written to hold there, and on its declared type again once a
/// call may have written it.
#[tokio::test]
async fn static_property_is_checked_against_its_narrowed_type() {
    let backend = create_test_backend();
    let uri = "file:///static_property.php";
    let text = r#"<?php
final class A { public A|B $v; public function a(): void {} }
final class B { public A|B $v; public function b(): void {} }
class Maker {
    public function make(int $i): self { return $this; }
    public function get(): A|B { return new A(); }
    public function end(): void {}
}
class Other extends Maker { public function make(int $i): A { return new A(); } }
final class K {
    public static A|B $s;
    public static Maker $m;
    public static ?K $instance = null;
    public static function swap(): void { self::$s = new B(); }
    public function written(): void {
        self::$s->b();
        self::$s = new A();
        self::$s->b(); // reported
        self::$s->a();
        self::swap();
        self::$s->b();
    }
    public function checked(): void {
        if (self::$s instanceof A) {
            self::$s->b(); // reported
        } else {
            self::$s->b();
            self::$s->a(); // reported
        }
        self::$s->b();
    }
    public function named(): void {
        K::$s->b();
        K::$s = new A();
        K::$s->b(); // reported
        \K::$s->b();
        \K::$s = new A();
        \K::$s->b(); // reported
        static::$s->b();
        static::$s = new A();
        static::$s->b(); // reported
    }
    public function through(): void {
        self::$s->v->b();
        self::$s->v = new A();
        self::$s->v->b(); // reported
        self::$m->get()->b();
        if (self::$m->get() instanceof A) {
            self::$m->get()->b(); // reported
        }
    }
    public function chained(): void {
        self::$m->make(1)->end();
        self::$m = new Other();
        self::$m->make(1)->a();
        self::$m->make(1)->end(); // reported
    }
    public static function singleton(): void {
        if (self::$instance === null) {
            self::$instance = new self();
        }
        self::$instance->written();
        self::$instance->missing(); // reported
    }
}
trait UsesHostProperty {
    public function read(): void {
        if (self::$host !== null) {
            self::$host->a();
            self::$host->b(); // reported
        }
    }
}
class Host { use UsesHostProperty; public static ?A $host = null; }
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    // What `swap()` writes is read from the open file.
    crate::common::open_php_str(&backend, uri, text).await;
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// An element of a property is what the array last written to the property
/// holds, and what the property declares once a call may have written it or
/// when the array names no element.
#[tokio::test]
async fn element_of_a_reassigned_property_is_checked_against_the_new_array() {
    let backend = create_test_backend();
    let uri = "file:///reassigned_array_property.php";
    let text = r#"<?php
final class A { public function a(): void {} }
final class B { public function b(): void {} }
final class K {
    /** @var array<A|B> */
    public array $rows = [];
    /** @var array<A|B> */
    public static array $shared = [];
    /** @var array<string, array<A|B>> */
    public array $deep = [];
    public function swap(): void { $this->rows = [new B()]; }
    public function written(int $i): void {
        $this->rows[0]->b();
        $this->rows = [new A()];
        $this->rows[0]->b(); // reported
        $this->rows[$i]->b(); // reported
        $this->rows[0]->a();
        $this->swap();
        $this->rows[0]->b();
    }
    public function shared(): void {
        self::$shared[0]->b();
        self::$shared = [new A()];
        self::$shared[0]->b(); // reported
        self::$shared[0]->a();
    }
    public function other(K $k): void {
        $k->rows = [new A()];
        $k->rows[0]->b(); // reported
        $this->rows[0]->b();
    }
    public function deep(): void {
        $this->deep['x'] = [new A()];
        $this->deep['x'][0]->b(); // reported
        $this->deep['y'][0]->b();
    }
    public function pushed(): void {
        $this->rows = [new A()];
        $this->rows[] = new B();
        $this->rows[1]->b();
        $this->rows[1]->a(); // reported
    }
    public function vague(array $rows): void {
        $this->rows = $rows;
        $this->rows[0]->b();
        $this->rows[0]->missing(); // reported
        $this->rows = [];
        $this->rows[0]->b();
        $this->rows[0]->missing(); // reported
    }
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    // What `swap()` writes is read from the open file.
    crate::common::open_php_str(&backend, uri, text).await;
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// A call that returns what it is passed is checked against what the
/// property holds at that call, not at the first call written the same way,
/// in either direction and in every method of the class.
#[test]
fn call_passed_a_reassigned_property_is_checked_against_its_new_type() {
    let backend = create_test_backend();
    let uri = "file:///reassigned_property_argument.php";
    let text = r#"<?php
final class A { public A $next; public function a(): void {} }
final class B { public B $next; public function b(): void {} }
/**
 * @template T of object
 * @param T $x
 * @return T
 */
function pick(object $x): object { return $x; }
final class U {
    /**
     * @template T of object
     * @param T $x
     * @return T
     */
    public static function pick(object $x): object { return $x; }
}
final class K {
    public A|B $v;
    public static A|B $s;
    /** @var array<string, A|B> */
    public array $rows;
    public function own(): void {
        $this->v = new B();
        pick($this->v)->b();
        U::pick($this->v)->b();
        $this->v = new A();
        pick($this->v)->b(); // reported
        U::pick($this->v)->b(); // reported
        pick($this->v)->next->b(); // reported
    }
    public function again(): void {
        $this->v = new B();
        pick($this->v)->b();
        U::pick($this->v)->b();
        pick($this->v)->next->b();
    }
    public function other(K $x): void {
        $x->v = new B();
        pick($x->v)->b();
        $x->v = new A();
        pick($x->v)->b(); // reported
    }
    public function nested(): void {
        $this->v = new B();
        pick($this->v->next)->b();
        $this->v = new A();
        pick($this->v->next)->b(); // reported
    }
    public function element(): void {
        $this->rows['x'] = new B();
        pick($this->rows['x'])->b();
        $this->rows['x'] = new A();
        pick($this->rows['x'])->b(); // reported
    }
    public function fixed(): void {
        self::$s = new B();
        pick(self::$s)->b();
        self::$s = new A();
        pick(self::$s)->b(); // reported
    }
    public function checked(): void {
        if ($this->v instanceof B) {
            pick($this->v)->b();
        } else {
            pick($this->v)->b(); // reported
        }
    }
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// A static property holding a class name is read as that class before
/// `::`, and one holding a closure or an invokable object gives what calling
/// it returns, both as declared and as last written.
#[tokio::test]
async fn class_name_or_closure_in_a_static_property_keeps_its_type() {
    let backend = create_test_backend();
    let uri = "file:///static_property_values.php";
    let text = r#"<?php
final class A { public const int N = 1; public static ?A $one = null; public static function make(): A { return new A(); } public function a(): void {} }
final class B { public static function make(): B { return new B(); } public function b(): void {} }
final class Maker { public function __invoke(): A { return new A(); } }
class K {
    /** @var class-string<A> */
    public static string $cls = A::class;
    /** @var class-string<A>|null */
    public static ?string $maybe = null;
    /** @var class-string<A>|class-string<B> */
    public static string $either = A::class;
    /** @var \Closure(): A */
    public static \Closure $make;
    /** @var callable(): A */
    public static $call;
    public static Maker $maker;
    public static A $object;
    public static string $plain = '';
    public function named(): void {
        self::$cls::make();
        self::$cls::nope(); // reported
        static::$cls::nope(); // reported
        K::$cls::nope(); // reported
        self::$cls::make()->a();
        self::$cls::make()->b(); // reported
        self::$cls::N;
        self::$cls::NOPE; // reported
        self::$cls::$one->a();
        self::$cls::$one->b(); // reported
        self::$maybe::nope(); // reported
        self::$either::make();
        self::$either::nope(); // reported
        self::$object::make();
        self::$object::nope(); // reported
        self::$plain::anything();
    }
    public function called(): void {
        (self::$make)()->a();
        (self::$make)()->b(); // reported
        (static::$make)()->b(); // reported
        (K::$make)()->b(); // reported
        (self::$call)()->a();
        (self::$call)()->b(); // reported
        (self::$maker)()->a();
        (self::$maker)()->b(); // reported
    }
    public function writtenName(): void {
        self::$either::make()->a();
        self::$either = A::class;
        self::$either::make()->b(); // reported
        self::$either = B::class;
        self::$either::make()->b();
        self::$either::make()->a(); // reported
        self::$either::nope(); // reported
        self::$plain = A::class;
        self::$plain::nope(); // reported
    }
    public function writtenClosure(): void {
        (self::$call)()->a();
        self::$call = fn(): B => new B();
        (self::$call)()->b();
        (self::$call)()->a(); // reported
    }
}
class Instance {
    /** @var class-string<A>|class-string<B> */
    public string $either = A::class;
    /** @var callable(): A */
    public $call;
    public function written(): void {
        $this->either::make()->a();
        $this->either = B::class;
        $this->either::nope(); // reported
        $this->either::make()->a(); // reported
        ($this->call)()->a();
        $this->call = fn(): B => new B();
        ($this->call)()->a(); // reported
        $cls = A::class;
        $cls::make()->a();
        $cls = B::class;
        $cls::make()->a(); // reported
    }
}
class Child extends K {
    public function inherited(): void {
        parent::$cls::nope(); // reported
        (parent::$make)()->b(); // reported
    }
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    crate::common::open_php_str(&backend, uri, text).await;
    let diags = unknown_member_diagnostics_with_scope_cache(&backend, uri, text);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, expected, "{diags:#?}");
}

/// A property read after a call is checked against what the call's receiver
/// holds there, and against what a check left the call itself holding, not
/// against the first read written the same way.
#[test]
fn property_after_a_call_on_a_reassigned_receiver_uses_its_new_type() {
    let backend = create_test_backend();
    let uri = "file:///reassigned_receiver_before_call.php";
    let text = r#"<?php
class A {
    public A $self;
    public function mk(): A { return $this; }
    public function get(int $i): A { return $this; }
}
class B {
    public B $self;
    public function mk(): B { return $this; }
    public function get(int $i): B { return $this; }
    public function b(): void {}
}
final class K {
    public A|B $v;
    public static A|B $s;
    /** @var array<int, A|B> */
    public array $rows;
    public function find(int $i): A|B { return $this->v; }
    public function own(): void {
        $this->v = new B();
        $this->v->mk()->self->b();
        $this->v->get(1)->self->b();
        $this->v->get(1)->mk()->b();
        $this->v = new A();
        $this->v->mk()->self->b(); // reported
        $this->v->get(1)->self->b(); // reported
        $this->v->get(1)->mk()->b(); // reported
    }
    public function again(): void {
        $this->v = new B();
        $this->v->mk()->self->b();
        $this->v->get(1)->self->b();
        $this->v->get(1)->mk()->b();
    }
    public function other(K $x): void {
        $x->v = new B();
        $x->v->mk()->self->b();
        $x->v = new A();
        $x->v->mk()->self->b(); // reported
    }
    public function fixed(): void {
        self::$s = new B();
        self::$s->mk()->self->b();
        self::$s = new A();
        self::$s->mk()->self->b(); // reported
    }
    public function element(): void {
        $this->rows[0] = new B();
        $this->rows[0]->mk()->self->b();
        $this->rows[0] = new A();
        $this->rows[0]->mk()->self->b(); // reported
    }
    public function elementOfReassigned(): void {
        $this->rows = [new B()];
        $this->rows[0]->mk()->self->b();
        $this->rows = [new A()];
        $this->rows[0]->mk()->self->b(); // reported
    }
    public function checkedCall(): void {
        if ($this->find(1) instanceof B) {
            $this->find(1)->self->b();
            $this->find(1)->mk()->b();
        } else {
            $this->find(1)->self->b(); // reported
            $this->find(1)->mk()->b(); // reported
        }
    }
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// A property read off a call is checked against what the call's receiver,
/// the call, or the property itself holds there, not at the first read
/// written the same way.
#[test]
fn property_of_a_call_is_checked_against_what_the_scope_holds_there() {
    let backend = create_test_backend();
    let uri = "file:///property_of_call_on_reassigned_receiver.php";
    let text = r#"<?php
final class A {
    public A $self;
    public function mk(int $i = 0): A { return $this; }
}
final class B {
    public B $self;
    public function mk(int $i = 0): B { return $this; }
    public function b(): void {}
}
final class Box {
    public A|B $item;
}
final class K {
    public A|B $v;
    public static A|B $s;
    public Box $box;
    public function either(): A|B { return $this->v; }
    public function box(): Box { return $this->box; }
    public function own(): void {
        $this->v = new B();
        $this->v->mk()->self->b();
        $this->v->mk(1)->self->b();
        $this->v->mk()->self->mk()->self->b();
        $this->v = new A();
        $this->v->mk()->self->b(); // reported
        $this->v->mk(1)->self->b(); // reported
        $this->v->mk()->self->mk()->self->b(); // reported
    }
    public function again(): void {
        $this->v = new B();
        $this->v->mk()->self->b();
    }
    public function other(K $x): void {
        $x->v = new B();
        $x->v->mk()->self->b();
        $x->v = new A();
        $x->v->mk()->self->b(); // reported
    }
    public function fixed(): void {
        self::$s = new B();
        self::$s->mk()->self->b();
        self::$s = new A();
        self::$s->mk()->self->b(); // reported
    }
    public function checkedCall(): void {
        if ($this->either() instanceof B) {
            $this->either()->self->b();
        } else {
            $this->either()->self->b(); // reported
        }
    }
    public function checkedProperty(): void {
        if ($this->box()->item instanceof B) {
            $this->box()->item->b();
        } else {
            $this->box()->item->b(); // reported
        }
    }
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// `GMP` and `BcMath\Number` overload the arithmetic operators, so what an
/// operator, a compound assignment, a step or `pow()` produces from one is
/// an object whose members are known, wherever it is stored.
#[test]
fn members_of_an_overloaded_operator_result_are_checked() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class GMP { public function local(): void {} }
class Other { public function real(): void {} }
class Invoice {
    public $total;
    public \GMP $typed;
    public function sum(\GMP $net, \GMP $tax, ?\GMP $maybe, \BcMath\Number $price, Other $other): void {
        $sum = $net + $tax;
        $sum->nope(); // reported
        $sum->local(); // reported
        $chain = $tax + 1 + 2 * $tax;
        $chain->nope(); // reported
        $nullable = $maybe + 1;
        $nullable->nope(); // reported
        $mask = $net | 1;
        $mask->nope(); // reported
        $negated = -$net;
        $negated->nope(); // reported
        $inverted = ~$net;
        $inverted->nope(); // reported
        $power = pow($net, 2);
        $power->nope(); // reported
        $either = $net ** $other;
        $either->real();
        $either->nope(); // reported
        $third = $price / 3;
        $third->add(1);
        $third->nope(); // reported
        $running = $net;
        $running -= 1;
        $running->nope(); // reported
        $value = ($net %= 7);
        $value->nope(); // reported
        $rows = ['a' => $tax];
        $rows['a'] += 1;
        $rows['a']->nope(); // reported
        $this->typed++;
        $this->typed->nope(); // reported
        $cast = (object) $other;
        $cast->real();
        $cast->nope(); // reported
        $this->total = $sum;
    }
    public function run(): void {
        $this->total->nope(); // reported
    }
    public function numbers(int $a, int $b): void {
        $row = (object) ['sum' => $a + $b];
        echo $row->sum;
    }
}
"#;
    // What `sum()` assigns to `$total` is read from the open file.
    backend
        .open_files()
        .write()
        .insert(uri.to_string(), std::sync::Arc::new(text.to_string()));
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// An untyped property reads as every class its class assigns it, not only
/// as the ones the parser can tell without resolving anything, and keeps
/// what a generic instance binds.
#[tokio::test]
async fn untyped_property_reads_as_everything_it_is_assigned() {
    let backend = create_test_backend();
    let uri = "file:///untyped_property_union.php";
    let text = r#"<?php
class Mailer { public function send(): void {} }
class Courier { public function post(): void {} }
class Router {
    public $current;
    public $maybe;
    public function start(Mailer $mailer, ?Mailer $maybe): void {
        $this->current = $mailer;
        $this->maybe = $maybe;
    }
    public function swap(): void {
        $this->current = $this->courier();
        $this->maybe = $this->courier();
    }
    private function courier(): Courier { return new Courier(); }
    public function run(): void {
        $this->current->post();
        $this->current->send();
        $this->current->missing(); // reported
        $this->maybe?->post();
        $kept = $this->current;
        $kept->post();
        $kept->missing(); // reported
        $this->current = $this->courier();
        $this->current->send(); // reported
    }
}
function f(Router $router): void {
    $router->current->post();
    $router->current->missing(); // reported
}
class Model { public function base(): void {} }
class User extends Model { public function name(): void {} }
/** @template T of Model */
class Box {
    public $open;
    /** @param T $item */
    public function __construct($item) { $this->open = $item; }
}
/** @param Box<User> $box */
function g(Box $box): void {
    $box->open->name();
    $box->open->missing(); // reported
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    crate::common::open_php_str(&backend, uri, text).await;
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// An operator or a cast in parentheses is a receiver like the variable it
/// could have been assigned to first.
#[test]
fn members_of_a_parenthesized_operator_are_checked() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class Foo {
    public Foo $next;
    public function real(): Foo { return $this; }
}
class Invoker { public function __invoke(): Foo { return new Foo(); } }
/** @param array<string, Foo> $a
 *  @param array<string, Foo> $b */
function f(\GMP $net, Foo $foo, int|Foo $either, mixed $any, array $a, array $b, string $s, Invoker $call): void {
    ($net * 2)->nope(); // reported
    (-$net)->nope(); // reported
    (~$net)->nope(); // reported
    ($net ** 2)->nope(); // reported
    ($net * 2 + $net)->nope(); // reported
    ((object) $foo)->nope(); // reported
    ((object) $foo)->real()->nope(); // reported
    ((object) $foo)->next->nope(); // reported
    ((object) $foo)->real()->next->real();
    (@$net)->nope(); // reported
    (@$foo)->real();
    ($a + $b)['k']->real();
    ($a + $b)['k']->nope(); // reported
    ((object) $any)->anything;
    ((object) $any)->anything();
    ((object) $call)()->real();
    ((object) $call)()->nope(); // reported
    $ok = $either instanceof Foo && ((object) $either)->real();
    $ok = $either instanceof Foo && ((object) $either)->nope(); // reported
    echo ((object) ['sum' => 1])->sum;
    ('App\\' . $s)::make();
    (!$any ?: $foo)->real();
    (!$any ?: $foo)->nope(); // reported
    ($any ? (object) $foo : null)->nope(); // reported
    ('strto' . 'upper')('x');
}
"#;
    let expected: Vec<u32> = text
        .lines()
        .enumerate()
        .filter(|(_, line)| line.ends_with("// reported"))
        .map(|(number, _)| number as u32)
        .collect();
    let lines: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, expected);
}

/// A `??` or a ternary used directly as a receiver is the value of either
/// operand, each read as the condition narrowed it.
#[test]
fn members_of_a_branching_receiver_are_checked_on_every_operand() {
    let backend = create_test_backend_with_full_stubs();
    let mut config = backend.config();
    config.diagnostics.partial_union_members = Some(true);
    backend.set_config(config);
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class A {
    public ?A $next;
    public static function make(): static { return new static(); }
    public function onA(): A { return $this; }
    public function both(): A { return $this; }
}
class B {
    public ?B $next;
    public function onB(): B { return $this; }
    public function both(): B { return $this; }
}
class Holder {
    public A|B $either;
    public ?A $maybe;
    public function test(B $b): void {
        ($this->either instanceof A ? $this->either : new A())->onA();
        ($this->maybe ?? $b)->both();
        ($this->maybe ?? $b)->nope(); // not found on any of
        if ($this->either instanceof B) {
            ($b->next ? $this->either : $b)->onB();
        }
    }
}
function f(bool $c, ?A $a, B $b, A|B $either, ?string $class): void {
    ($c ? new A() : $b)->onB(); // but not on
    ($a ?? $b)->onB(); // but not on
    ($a ?: $b)->onB(); // but not on
    ($a ?? $b)->both()->onB(); // but not on
    ($a ?? $b)->both()->both();
    ($a?->next ?? $b->next ?? $b)->nope(); // not found on any of
    ($either instanceof A ? $either : new A())->onA();
    ($either instanceof A ? new B() : $either)->onB();
    ($either instanceof A ? $either->onA() : $either->onB())->both();
    ($either instanceof A ? $either : ($c ? new A() : new A()))->onB(); // A::onB() not found
    ($a !== null ? $a : new A())->onA();
    ($a ?? throw new \Exception())->onA();
    ($a ?? throw new \Exception())->onB(); // A::onB() not found
    ($c ? [$b] : [$a, $b])[0]->both();
    ($c ? A::class : A::class)::make()->onA();
    ($c ? A::class : A::class)::nope(); // A::nope() not found
    ($class ?? A::class)::make();
    ($c ? $b : match (true) { default => $b })->onB();
}
"#;
    let expected: Vec<(u32, &str)> = text
        .lines()
        .enumerate()
        .filter_map(|(number, line)| Some((number as u32, line.split_once("; // ")?.1)))
        .collect();
    let line_of = |d: &Diagnostic| d.range.start.line;
    let found = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = found.iter().map(line_of).collect();
    let wanted: Vec<u32> = expected.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, wanted, "{found:?}");
    // Only the members no operand has are errors on their own.
    let missing: Vec<u32> = expected
        .iter()
        .filter(|(_, message)| !message.contains("but not on"))
        .map(|(line, _)| *line)
        .collect();
    let cached: Vec<u32> = unknown_member_diagnostics_with_scope_cache(&backend, uri, text)
        .iter()
        .map(line_of)
        .collect();
    assert_eq!(cached, missing);
    for (diag, (_, message)) in found.iter().zip(expected) {
        let text = message_text(&diag.message);
        assert!(text.contains(message), "{text} / {message}");
    }
}

/// A `match` or an anonymous class counts as a receiver, on its own and as
/// an operand of a `??` or a ternary.
#[test]
fn members_of_a_match_or_anonymous_class_receiver_are_checked() {
    let backend = create_test_backend_with_full_stubs();
    let mut config = backend.config();
    config.diagnostics.partial_union_members = Some(true);
    backend.set_config(config);
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class A {
    public function onA(): A { return $this; }
    public function both(): A { return $this; }
}
class B {
    public function onB(): B { return $this; }
    public function both(): B { return $this; }
}
/**
 * @template T
 * @param T $value
 * @return T
 */
function same(mixed $value): mixed { return $value; }
function f(bool $c, ?A $a, B $b, A|B $either, int $n, string $file): void {
    ($c ? $b : match (true) { default => $a })->onA(); // but not on
    ($c ? $b : match (true) { default => $a })->both();
    ($c ? $b : match (true) { default => $a })->nope(); // not found on any of
    (match (true) { default => $b })->onB();
    (match (true) { default => $b })->onA(); // B::onA() not found
    (match ($n) { 1, 2 => new A(), 3 => throw new \Exception(), default => $b })->both()->both();
    (match ($n) { 1, 2 => new A(), 3 => throw new \Exception(), default => $b })->onB(); // but not on
    (match (true) { $either instanceof A => $either, default => new A() })->onA();
    (match (true) { $either instanceof A => new B(), default => $either })->onB();
    (match ($n) { 1 => new A(), default => include $file })->nope(); // A::nope() not found
    (match (include $file) { 1 => new A(), default => new A() })->onB(); // A::onB() not found
    ($c ? $b : include $file)->nope(); // B::nope() not found
    ($c ? $b : new class { public function anon(): void {} })->anon(); // but not on
    ($c ? $b : new class { public function onB(): void {} })->onB();
    (new class { public function anon(): void {} })->anon();
    (new class { public function anon(): void {} })->nope(); // not found
    (new class extends A { public function anon(): void {} })->both()->onB(); // A::onB() not found
    (match ($n) { 1 => $b, default => new class extends B {} })->onB();
    same(new class extends B {})->onB();
    same(match (true) { default => $b })->onB();
    same(match (true) { default => $b })->onA(); // B::onA() not found
}
"#;
    let expected: Vec<(u32, &str)> = text
        .lines()
        .enumerate()
        .filter_map(|(number, line)| Some((number as u32, line.split_once("; // ")?.1)))
        .collect();
    let found = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = found.iter().map(|d| d.range.start.line).collect();
    let wanted: Vec<u32> = expected.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, wanted, "{found:?}");
    for (diag, (_, message)) in found.iter().zip(expected) {
        let text = message_text(&diag.message);
        assert!(text.contains(message), "{text} / {message}");
    }
}

/// A `match` whose conditions are too long to keep still has every arm.
#[test]
fn members_of_a_long_match_receiver_are_checked_on_every_arm() {
    let backend = create_test_backend();
    let arms: String = (0..40)
        .map(|i| format!("'some_long_condition_{i}' => new {}(), ", ["A", "B"][i % 2]))
        .collect();
    let text = format!(
        "<?php\nclass A {{ public function both(): void {{}} public function onA(): void {{}} }}\n\
         class B {{ public function both(): void {{}} }}\n\
         function f(string $s): void {{\n\
         (match ($s) {{ {arms} }})->both();\n\
         (match ($s) {{ {arms} }})->onA();\n\
         (match ($s) {{ {arms} }})->nope();\n}}\n"
    );
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", &text);
    let nope: Vec<_> = diags
        .iter()
        .filter(|d| message_text(&d.message).contains("nope"))
        .collect();
    assert_eq!(nope.len(), 1, "{diags:?}");
    assert!(diags.iter().all(|d| d.range.start.line != 4), "{diags:?}");
}

/// A `match` or an anonymous class used directly as a receiver, or as a
/// branch or an argument of one, is typed like it is when it is assigned to
/// a variable first.
#[test]
fn a_match_or_anonymous_class_receiver_is_typed_like_an_assigned_one() {
    let backend = create_test_backend_with_full_stubs();
    let mut config = backend.config();
    config.diagnostics.partial_union_members = Some(true);
    config.diagnostics.unresolved_member_access = Some(true);
    backend.set_config(config);
    let uri = "file:///test.php";
    let text = r#"<?php
namespace App;
class A {
    public function onA(): A { return $this; }
    public function both(): A { return $this; }
}
class B {
    public static function make(): B { return new B(); }
    public function onB(): B { return $this; }
    public function both(): B { return $this; }
}
/**
 * @template T
 * @param T $value
 * @return T
 */
function same(mixed $value): mixed { return $value; }
/**
 * @template T
 * @param callable(): T $make
 * @return T
 */
function run(callable $make): mixed { return $make(); }
class Holder {
    private A|B $either;
    public function test(): object {
        (match (true) { $this->either instanceof A => $this->either, default => new A() })->onA();
        (new class($this) { public function __construct(public Holder $holder) {} })->holder->test();
        return (new class extends A { })->onA()->nope(); // A::nope() not found
    }
}
function f(bool $c, ?A $a, B $b, A|B $either, int $n, string $name): void {
    ($c ? $b : match (true) { default => $a })->onA(); // but not on
    ($c ? $b : new class { public function anon(): void {} })->anon(); // but not on
    ($a ?? match ($n) { 1, 2 => $b, default => $b })->both()->nope(); // not found on any of
    (match ($n) { 1, 2 => $a, default => $b })->both();
    (match ($n) { 1, 2 => $a, default => $b })->nope(); // not found on any of
    (match ($n) { 1 => $b, default => throw new \Exception() })->onA(); // B::onA() not found
    (match (true) { $either instanceof A => $either->onA(), default => $either->onB() })->both();
    (match ($either::class) { A::class => $either, default => new A() })->onA();
    (match ($n) { 1 => B::class, default => B::class })::make()->nope(); // B::nope() not found
    (match ($n) { 1 => fn() => $b, default => fn() => $b })()->nope(); // B::nope() not found
    (match ($n) { default => [$b] })[0]->nope(); // B::nope() not found
    (new class { public function anon(): void {} })->anon();
    (new class { public function anon(): void {} })->nope(); // nope() not found on anonymous class
    (clone new class { public function anon(): void {} })->nope(); // nope() not found on anonymous class
    same(match ($n) { 1 => $b, default => $b })->nope(); // B::nope() not found
    same(new class { public function anon(): void {} })->anon();
    same(new class { public function anon(): void {} })->nope(); // nope() not found on anonymous class
    run(fn() => match (true) { $either instanceof A => $either, default => new A() })->onA();
    run(fn() => new class { public function anon(): void {} })->nope(); // nope() not found on anonymous class
    run(function () { return new class { public function anon(): void {} }; })->nope(); // nope() not found on anonymous class
    (new class { public $any; })->any->nope(); // the type of (new class { … })->any could not
}
"#;
    let expected: Vec<(u32, &str)> = text
        .lines()
        .enumerate()
        .filter_map(|(number, line)| Some((number as u32, line.split_once("; // ")?.1)))
        .collect();
    let found = unknown_member_diagnostics(&backend, uri, text);
    let lines: Vec<u32> = found.iter().map(|d| d.range.start.line).collect();
    let wanted: Vec<u32> = expected.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, wanted, "{found:?}");
    for (diag, (_, message)) in found.iter().zip(expected) {
        let text = message_text(&diag.message);
        assert!(text.contains(message), "{text} / {message}");
    }
}

/// The condition of a ternary or a `match` narrows its branches when it is
/// an argument of a call that is itself a receiver.
#[test]
fn a_chained_call_reads_a_branching_argument_with_its_condition() {
    let backend = create_test_backend_with_full_stubs();
    let mut config = backend.config();
    config.diagnostics.partial_union_members = Some(true);
    backend.set_config(config);
    let text = r#"<?php
namespace App;
class A { public function onA(): void {} }
class B { public function onB(): void {} }
/**
 * @template T
 * @param T $value
 * @return T
 */
function same(mixed $value): mixed { return $value; }
/**
 * @template T
 * @param array<T> $values
 * @return T
 */
function first(array $values): mixed { return reset($values); }
/** @return ($value is A ? A : B) */
function pick(mixed $value): object { return $value; }
class Tools {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public static function same(mixed $value): mixed { return $value; }
}
/** @param A|list<A> $many */
function f(A|B $either, A|array $many, bool $c): void {
    same($either instanceof A ? $either : new A())->onA();
    same($either instanceof A ? $either : new A())->onB(); // A::onB() not found
    same(($either instanceof A ? $either : new A()))->onA();
    same($either instanceof A ? new B() : $either)->onB();
    same(match (true) { $either instanceof A => $either, default => new A() })->onA();
    same(match (true) { $either instanceof A => $either, default => new A() })->onB(); // A::onB() not found
    same(same($either instanceof A ? $either : new A()))->onA();
    Tools::same($either instanceof A ? $either : new A())->onA();
    Tools::same($either instanceof A ? $either : new A())->onB(); // A::onB() not found
    first(is_array($many) ? $many : [$many])->onA();
    first(is_array($many) ? $many : [$many])->onB(); // A::onB() not found
    pick($either instanceof A ? $either : new A())->onA();
    pick($either instanceof A ? $either : new A())->onB(); // A::onB() not found
    same($c ? $either : new A())->onA(); // but not on
    same($c ? unknown() : new A())->onB(); // T could not be resolved
}
"#;
    let expected: Vec<(u32, &str)> = text
        .lines()
        .enumerate()
        .filter_map(|(number, line)| Some((number as u32, line.split_once("; // ")?.1)))
        .collect();
    let found = unknown_member_diagnostics(&backend, "file:///test.php", text);
    let lines: Vec<u32> = found.iter().map(|d| d.range.start.line).collect();
    let wanted: Vec<u32> = expected.iter().map(|(line, _)| *line).collect();
    assert_eq!(lines, wanted, "{found:?}");
    for (diag, (_, message)) in found.iter().zip(expected) {
        let text = message_text(&diag.message);
        assert!(text.contains(message), "{text} / {message}");
    }
}

const UNBOUND_ASSERTING_BAG: &str = r#"<?php
class Order { public function id(): int { return 1; } }
/**
 * @template TValue
 */
class Bag {
    /** @return TValue|null */
    public function first() { return null; }
    /**
     * @phpstan-assert-if-true null $this->first()
     * @phpstan-assert-if-false TValue $this->first()
     */
    public function isEmpty(): bool { return true; }
}
class RawBag extends Bag {}
/** @extends Bag<Order> */
class OrderBag extends Bag {}
/** @template TItem of Order */
class Holder {
    /** @phpstan-assert-if-true TItem $value */
    public function holds(mixed $value): bool { return true; }
}
class RawHolder extends Holder {}
"#;

/// A class that extends a generic one without saying what its template is
/// takes no type from an assertion that names the template, rather than the
/// template's bare name.
#[test]
fn an_inherited_assertion_naming_an_unbound_template_proves_nothing() {
    let php = format!(
        "{UNBOUND_ASSERTING_BAG}{}",
        r#"function test(RawBag $raw, OrderBag $orders): void {
    if ($raw->isEmpty() || $orders->isEmpty()) { return; }
    $raw->first()->total();
    $orders->first()->total();
}
"#
    );
    let backend = create_test_backend();
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", &php);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(messages.len(), 1, "got: {messages:?}");
    assert!(messages[0].contains("Order"), "got: {messages:?}");
}

/// The same assertion on a template with a bound promises the bound where the
/// check holds, and says nothing of a value that fails it.
#[test]
fn an_inherited_assertion_naming_an_unbound_template_promises_its_bound() {
    let php = format!(
        "{UNBOUND_ASSERTING_BAG}{}",
        r#"function test(RawHolder $holder, mixed $value, Order $order): void {
    if ($holder->holds($value)) { $value->total(); }
    if (!$holder->holds($order)) { $order->total(); }
}
"#
    );
    let backend = create_test_backend();
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", &php);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(messages.len(), 2, "got: {messages:?}");
    assert!(
        messages.iter().all(|message| message.contains("Order")),
        "got: {messages:?}"
    );
}

/// What a bare `Generator` yields is unknown; its elements are not a class
/// called `TYield`.
#[test]
fn elements_of_a_bare_generator_are_not_its_template_names() {
    let php = r#"<?php
/**
 * @template-covariant TKey
 * @template-covariant TYield
 * @template TSend
 * @template-covariant TReturn
 * @implements Iterator<TKey, TYield>
 */
final class Generator implements Iterator {
    /** @return TYield */
    public function current(): mixed {}
    /** @return TKey */
    public function key(): mixed {}
}
interface Iterator {}
function test(Generator $rows): void {
    foreach ($rows as $key => $row) {
        $key->total();
        $row->total();
    }
}
"#;
    let backend = create_test_backend();
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", php);
    assert!(diags.is_empty(), "got: {diags:?}");
}

/// Calling what a call returned gives what the closure returns, which a bare
/// `Closure` leaves unknown, and never the closure itself.
#[test]
fn calling_a_returned_closure_is_not_the_closure() {
    let php = r#"<?php
class Row { public int $key = 1; }
class Limits {
    public ?\Closure $prop = null;
    public function bare(): \Closure { return fn ($x) => new Row(); }
    public static function make(): ?\Closure { return null; }
    /** @return \Closure(string): Row */
    public function typed(): \Closure { return fn (string $x) => new Row(); }
    public function test(): void {
        $this->bare()('x')->key;
        $this->bare()('x')->each()->key;
        self::make()('x')->key;
        ($this->prop)('x')->key;
        bare()('x')->key;
        $this->typed()('x')->key;
        $this->typed()('x')->missing;
        $this->bare()->missing;
    }
}
function bare(): \Closure { return fn ($x) => new Row(); }
"#;
    let backend = create_test_backend_with_closure_stub();
    let diags = unknown_member_diagnostics(&backend, "file:///test.php", php);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [15, 16], "got: {diags:?}");
}

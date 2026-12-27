//! Rename of class members: methods, properties, constants declared on a
//! class, and enum cases.

use crate::common::{
    apply_edits, create_initialized_psr4_workspace, create_test_backend,
    create_test_backend_with_full_stubs, edits_for_uri, line_char_of, open_php, prepare_rename,
    rename, rename_result,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

// ─── Method Rename ──────────────────────────────────────────────────────────

#[tokio::test]
async fn rename_method() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Service {\n",
        "    public function process(): void {}\n",
        "}\n",
        "function demo(): void {\n",
        "    $s = new Service();\n",
        "    $s->process();\n",
        "    $s->process();\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Rename from call site (line 6).
    let edit = rename(&backend, &uri, 6, 9, "execute").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for method rename"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    // Should find: declaration (L2) + 2 call sites (L6, L7) = at least 3.
    assert!(
        file_edits.len() >= 3,
        "Expected at least 3 edits for process, got {}",
        file_edits.len()
    );

    for te in &file_edits {
        assert_eq!(te.new_text, "execute");
    }
}

/// PHP calls a magic method by its name, so renaming one would break it:
/// neither the declaration nor a call offers the rename, and a rename the
/// editor sends anyway produces no edit.
#[tokio::test]
async fn magic_methods_are_not_renamed() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///magic.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Service {\n",
        "    public function __construct() {}\n",
        "    public function __toString(): string { return ''; }\n",
        "}\n",
        "function demo(Service $s): void {\n",
        "    $s->__toString();\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    for (line, character) in [(2, 22), (3, 22), (6, 10)] {
        assert!(
            prepare_rename(&backend, &uri, line, character)
                .await
                .is_none(),
            "{line}:{character} offers a rename"
        );
        assert!(
            rename(&backend, &uri, line, character, "build")
                .await
                .is_none(),
            "{line}:{character} renames"
        );
    }
}

#[tokio::test]
async fn rename_static_method() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Factory {\n",
        "    public static function create(): self { return new self(); }\n",
        "}\n",
        "function demo(): void {\n",
        "    Factory::create();\n",
        "    Factory::create();\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let edit = rename(&backend, &uri, 5, 14, "build").await;
    assert!(edit.is_some());

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    assert!(
        file_edits.len() >= 3,
        "Expected at least 3 edits for create, got {}",
        file_edits.len()
    );

    for te in &file_edits {
        assert_eq!(te.new_text, "build");
    }
}

// ─── Property Rename ────────────────────────────────────────────────────────

#[tokio::test]
async fn rename_property_from_access() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class User {\n",
        "    public string $name = '';\n",
        "    public function greet(): string {\n",
        "        return $this->name;\n",
        "    }\n",
        "}\n",
        "function demo(): void {\n",
        "    $u = new User();\n",
        "    $u->name = 'Alice';\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Rename from access site (line 9, `$u->name`).
    let edit = rename(&backend, &uri, 9, 9, "displayName").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for property rename"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    // Should have edits for: declaration ($name), $this->name, $u->name.
    assert!(
        file_edits.len() >= 3,
        "Expected at least 3 edits for name property, got {}",
        file_edits.len()
    );

    // The declaration site includes `$`, access sites don't.
    for te in &file_edits {
        assert!(
            te.new_text == "displayName" || te.new_text == "$displayName",
            "Unexpected edit text: {}",
            te.new_text
        );
    }
}

#[tokio::test]
async fn rename_property_from_a_clone_with_key() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "final class Point {\n",
        "    public function __construct(public int $x) {}\n",
        "}\n",
        "$p = new Point(1);\n",
        "$copy = clone($p, ['x' => 2]);\n",
        "echo $p->x;\n",
    );

    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "'x'");
    let edit = rename(&backend, &uri, line, character + 1, "left")
        .await
        .expect("Expected a workspace edit for property rename");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(
        updated,
        concat!(
            "<?php\n",
            "final class Point {\n",
            "    public function __construct(public int $left) {}\n",
            "}\n",
            "$p = new Point(1);\n",
            "$copy = clone($p, ['left' => 2]);\n",
            "echo $p->left;\n",
        ),
    );
}

#[tokio::test]
async fn rename_promoted_property_from_parameter() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class SomeService {\n",
        "    public function __construct(\n",
        "        private int $someField,\n",
        "    ) {}\n",
        "\n",
        "    public function handle(): int {\n",
        "        return $this->someField;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Rename from the constructor-promoted parameter declaration itself.
    let (line, character) = line_char_of(text, "$someField,");
    let edit = rename(&backend, &uri, line, character, "otherField").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for promoted property rename"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    // Should have edits for: the promoted parameter and $this->someField.
    assert!(
        file_edits.len() >= 2,
        "Expected at least 2 edits for someField, got {}",
        file_edits.len()
    );

    // The declaration site includes `$`, the `$this->` access site doesn't.
    for te in &file_edits {
        assert!(
            te.new_text == "otherField" || te.new_text == "$otherField",
            "Unexpected edit text: {}",
            te.new_text
        );
    }

    let updated = apply_edits(text, &file_edits);
    assert!(
        updated.contains("$this->otherField"),
        "Expected $this->someField usage to cascade to otherField:\n{updated}"
    );
}

const EMAIL_PROPERTY_AND_METHOD: &str = concat!(
    "<?php\n",
    "class User {\n",
    "    public function __construct(private string $email) {}\n",
    "    public function email(): string { return $this->email; }\n",
    "}\n",
    "function show(User $user): string { return $user->email(); }\n",
);

#[tokio::test]
async fn rename_property_leaves_the_method_of_the_same_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = EMAIL_PROPERTY_AND_METHOD;
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$email)");
    let edit = rename(&backend, &uri, line, character + 1, "address")
        .await
        .expect("Expected a workspace edit for property rename");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(
        updated,
        concat!(
            "<?php\n",
            "class User {\n",
            "    public function __construct(private string $address) {}\n",
            "    public function email(): string { return $this->address; }\n",
            "}\n",
            "function show(User $user): string { return $user->email(); }\n",
        )
    );
}

#[tokio::test]
async fn rename_method_leaves_the_property_of_the_same_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = EMAIL_PROPERTY_AND_METHOD;
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "email()");
    let edit = rename(&backend, &uri, line, character, "address")
        .await
        .expect("Expected a workspace edit for method rename");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(
        updated,
        concat!(
            "<?php\n",
            "class User {\n",
            "    public function __construct(private string $email) {}\n",
            "    public function address(): string { return $this->email; }\n",
            "}\n",
            "function show(User $user): string { return $user->address(); }\n",
        )
    );
}

const TOTAL_NAMED_IN_COMMENTS: &str = r#"<?php
class Order {
    public int $total = 0;
    public function total(): int { return $this->total; }
}
/**
 * Adds {@see Order::total()} to {@see Order::$total}.
 *
 * @see Order::total()
 * @see Order::$total
 * @see \Order#total()
 * @see \Order#$total
 * @covers Order::total()
 * @uses Order::$total
 */
function show(Order $order): int { return $order->total() + $order->total; }
"#;

/// `()` and `$` are how a comment tells a method from a property.
#[tokio::test]
async fn a_comment_that_names_the_other_member_does_not_stop_or_join_a_rename() {
    for (needle, offset, from, to) in [
        ("total(): int", 0, "total()", "sum()"),
        ("$total = 0", 1, "$total", "$sum"),
    ] {
        let backend = create_test_backend();
        let uri = Uri::parse("file:///test.php").unwrap();
        let text = TOTAL_NAMED_IN_COMMENTS;
        open_php(&backend, &uri, text).await;

        let (line, character) = line_char_of(text, needle);
        let edit = rename(&backend, &uri, line, character + offset, "sum")
            .await
            .unwrap_or_else(|| panic!("no rename of {from}"));
        let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
        let mut expected = text.replace(from, to);
        if from == "$total" {
            expected = expected
                .replace("$this->total;", "$this->sum;")
                .replace("$order->total;", "$order->sum;");
        }
        assert_eq!(updated, expected);
    }
}

/// The same rename started on the name in the comment.
#[tokio::test]
async fn a_rename_started_in_a_comment_reaches_only_the_member_it_names() {
    for (needle, offset, new_name, kept, renamed) in [
        ("@see Order::total()", 12, "sum", "$total", "total()"),
        ("@see Order::$total", 13, "sum", "total()", "$total"),
        ("@covers Order::total()", 15, "sum", "$total", "total()"),
    ] {
        let backend = create_test_backend();
        let uri = Uri::parse("file:///test.php").unwrap();
        let text = TOTAL_NAMED_IN_COMMENTS;
        open_php(&backend, &uri, text).await;

        let (line, character) = line_char_of(text, needle);
        let edit = rename(&backend, &uri, line, character + offset, new_name)
            .await
            .unwrap_or_else(|| panic!("no rename from {needle}"));
        let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
        assert!(!updated.contains(renamed), "{needle}: {updated}");
        assert_eq!(
            updated.matches(kept).count(),
            text.matches(kept).count(),
            "{needle}: {updated}"
        );
    }
}

/// A name that does not say its kind is the one member go-to-definition
/// picks, and PHPUnit's coverage metadata only ever names a method.
#[tokio::test]
async fn a_bare_name_is_renamed_with_the_one_member_it_stands_for() {
    let text = r#"<?php
use PHPUnit\Framework\Attributes\CoversMethod;
class Order {
    public int $total = 0;
    public function total(): int { return 1; }
}
/**
 * @see Order::total
 * @uses Order::total
 * @covers Order::total
 */
#[CoversMethod(Order::class, 'total')]
class OrderTest {}
"#;
    let property = text
        .replace("$total", "$sum")
        .replace("@see Order::total", "@see Order::sum")
        .replace("@uses Order::total", "@uses Order::sum");
    let method = text
        .replace("total()", "sum()")
        .replace("@covers Order::total", "@covers Order::sum")
        .replace("'total'", "'sum'");
    for (needle, offset, expected) in [
        ("$total = 0", 1, &property),
        ("@see Order::total", 12, &property),
        ("@uses Order::total", 13, &property),
        ("total(): int", 0, &method),
        ("@covers Order::total", 15, &method),
        ("'total'", 1, &method),
    ] {
        let backend = create_test_backend();
        let uri = Uri::parse("file:///test.php").unwrap();
        open_php(&backend, &uri, text).await;

        let (line, character) = line_char_of(text, needle);
        let edit = rename(&backend, &uri, line, character + offset, "sum")
            .await
            .unwrap_or_else(|| panic!("no rename from {needle}"));
        let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
        assert_eq!(&updated, expected, "{needle}");
    }
}

/// The nearest class that declares the name decides what it stands for, as
/// it does for go-to-definition.
#[tokio::test]
async fn a_bare_name_on_a_subclass_stands_for_what_the_subclass_declares() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = r#"<?php
class Order {
    public int $total = 0;
}
class Invoice extends Order {
    public function total(): int { return 1; }
}
/**
 * @see Order::total
 * @see Invoice::total
 */
function show(): void {}
"#;
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$total = 0");
    let edit = rename(&backend, &uri, line, character + 1, "sum")
        .await
        .expect("no rename of the property");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(
        updated,
        text.replace("$total", "$sum")
            .replace("@see Order::total", "@see Order::sum")
    );
}

/// A rename started on a method named in a comment is held to the interface
/// the method implements, as one started on the method is.
#[tokio::test]
async fn a_comment_naming_an_interface_method_does_not_rename_it_on_its_own() {
    let text = r#"<?php
interface Priced {
    public function total(): int;
}
class Order implements Priced {
    public function total(): int { return 1; }
}
/**
 * @see Order::total
 * @link Order::total()
 */
function show(): void {}
"#;
    for (needle, offset) in [
        ("total(): int { ", 0),
        ("@see Order::total", 12),
        ("@link Order::total()", 13),
    ] {
        let backend = create_test_backend();
        let uri = Uri::parse("file:///test.php").unwrap();
        open_php(&backend, &uri, text).await;
        let (line, character) = line_char_of(text, needle);
        let message = rename_result(&backend, &uri, line, character + offset, "sum")
            .await
            .expect_err(needle);
        assert!(message.contains("Priced::total()"), "{needle}: {message}");
    }
}

/// The punctuation of the sentence around a `@see` target is not part of it.
#[tokio::test]
async fn a_rename_reaches_a_see_target_followed_by_punctuation() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = r#"<?php
class Order {
    public function total(): int { return 0; }
}
/**
 * Not {@see Order::total().} but close.
 *
 * @see Order::total().
 * @see Order::total(), which adds it up
 * @see Order::total; or not
 * @see Order::total():
 * @link Order::total().
 */
function show(Order $order): int { return $order->total(); }
"#;
    open_php(&backend, &uri, text).await;

    for needle in ["total(): int", "total(), which"] {
        let (line, character) = line_char_of(text, needle);
        let edit = rename(&backend, &uri, line, character, "sum")
            .await
            .unwrap_or_else(|| panic!("no rename from {needle}"));
        let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
        assert_eq!(updated, text.replace("total", "sum"), "{needle}");
    }
}

/// `self` and `static` name the class the comment is written in.
#[tokio::test]
async fn a_rename_follows_self_and_static_in_a_comment() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = r#"<?php
class Order {
    public static int $total = 0;
    /** @see static::$total */
    public function total(): int { return self::$total; }
    /** Not {@see self::$total} but {@see self::total()}. */
    public function show(): int { return $this->total(); }
}
"#;
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "total(): int");
    let edit = rename(&backend, &uri, line, character, "sum")
        .await
        .expect("no rename of the method");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(updated, text.replace("total()", "sum()"));
}

/// A method only an `@method` tag declares is still told from the property.
#[tokio::test]
async fn a_comment_names_a_method_declared_by_a_tag() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = r#"<?php
/** @method int total() */
class Order {
    public int $total = 0;
    public function __call(string $name, array $arguments): int { return 0; }
}
/** @see Order::total() */
function show(Order $order): int { return $order->total() + $order->total; }
"#;
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$total = 0");
    let edit = rename(&backend, &uri, line, character + 1, "sum")
        .await
        .expect("no rename of the property");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(
        updated,
        text.replace("$total", "$sum")
            .replace("$order->total;", "$order->sum;")
    );
}

/// A comment may name a member through a class that inherits it, and names
/// an instance property the way code names a static one.
#[tokio::test]
async fn a_rename_started_in_a_comment_reaches_an_inherited_member() {
    let text = r#"<?php
class Base {
    public int $total = 0;
    public function total(): int { return $this->total; }
}
class Order extends Base {}
/** Adds {@see Order::total()} to {@see Order::$total}. */
function show(Order $order): int { return $order->total() + $order->total; }
"#;
    for (needle, from, to) in [
        ("total()} to", "total()", "sum()"),
        ("$total}", "$total", "$sum"),
    ] {
        let backend = create_test_backend();
        let uri = Uri::parse("file:///test.php").unwrap();
        open_php(&backend, &uri, text).await;

        let (line, character) = line_char_of(text, needle);
        let edit = rename(&backend, &uri, line, character + 1, "sum")
            .await
            .unwrap_or_else(|| panic!("no rename of {from}"));
        let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
        let mut expected = text.replace(from, to);
        if from == "$total" {
            expected = expected
                .replace("$this->total;", "$this->sum;")
                .replace("$order->total;", "$order->sum;");
        }
        assert_eq!(updated, expected);
    }
}

// ─── Class-Aware Member Rename ──────────────────────────────────────────────

#[tokio::test]
async fn rename_method_does_not_leak_to_unrelated_class() {
    // Two unrelated classes with the same method name.  Renaming the
    // method on one class must not touch the other.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // L0
        "class Dog {\n",                           // L1
        "    public function speak(): void {}\n",  // L2
        "}\n",                                     // L3
        "class Cat {\n",                           // L4
        "    public function speak(): void {}\n",  // L5
        "}\n",                                     // L6
        "function demo(Dog $d, Cat $c): void {\n", // L7
        "    $d->speak();\n",                      // L8
        "    $c->speak();\n",                      // L9
        "}\n",                                     // L10
    );

    open_php(&backend, &uri, text).await;

    // Rename speak() from the Dog::speak declaration (line 2, col 21).
    // "    public function speak(): void {}"
    //                     ^ col 20
    let edit = rename(&backend, &uri, 2, 21, "bark").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    // Dog::speak and $d->speak should be renamed to bark.
    assert!(
        result.contains("function bark()"),
        "Dog's method should be renamed to bark; got:\n{}",
        result
    );
    assert!(
        result.contains("$d->bark()"),
        "$d->speak() should become $d->bark(); got:\n{}",
        result
    );

    // Cat::speak and $c->speak must NOT be renamed.
    assert!(
        result.contains("class Cat {\n    public function speak(): void {}"),
        "Cat's method should remain speak; got:\n{}",
        result
    );
    assert!(
        result.contains("$c->speak()"),
        "$c->speak() should remain unchanged; got:\n{}",
        result
    );
}

#[tokio::test]
async fn rename_private_method_excludes_unresolved_same_name_calls() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Listener {\n",
        "    private function recalculate(): void {}\n",
        "    public function handle(): void {\n",
        "        $this->recalculate();\n",
        "    }\n",
        "}\n",
        "class Other {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
        "function demo($unknown, Other $other): void {\n",
        "    $unknown->recalculate();\n",
        "    $other->recalculate();\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let edit = rename(&backend, &uri, 2, 25, "calculate").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    assert!(
        result.contains("private function calculate(): void {}"),
        "Private declaration should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains("$this->calculate()"),
        "$this call should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains("$unknown->recalculate()"),
        "Unresolved same-name call should remain unchanged; got:\n{}",
        result
    );
    assert!(
        result.contains("$other->recalculate()"),
        "Resolved unrelated class call should remain unchanged; got:\n{}",
        result
    );
}

#[tokio::test]
async fn rename_listener_private_method_cross_file_stays_scoped() {
    let backend = create_test_backend();
    let uri_a = Uri::parse("file:///Listener.php").unwrap();
    let uri_b = Uri::parse("file:///Other.php").unwrap();
    let uri_c = Uri::parse("file:///Use.php").unwrap();

    let text_a = concat!(
        "<?php\n",
        "final class InvoiceListener {\n",
        "    private function recalculate(): void {}\n",
        "    public function handle(): void {\n",
        "        $this->recalculate();\n",
        "    }\n",
        "}\n",
    );

    let text_b = concat!(
        "<?php\n",
        "class PricingService {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
    );

    let text_c = concat!(
        "<?php\n",
        "function demo($unknown, PricingService $service): void {\n",
        "    $unknown->recalculate();\n",
        "    $service->recalculate();\n",
        "}\n",
    );

    open_php(&backend, &uri_a, text_a).await;
    open_php(&backend, &uri_b, text_b).await;
    open_php(&backend, &uri_c, text_c).await;

    let edit = rename(&backend, &uri_a, 2, 25, "calculate").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let edit = edit.unwrap();
    let edits_a = edits_for_uri(&edit, &uri_a);
    let edits_b = edits_for_uri(&edit, &uri_b);
    let edits_c = edits_for_uri(&edit, &uri_c);

    let result_a = apply_edits(text_a, &edits_a);
    let result_b = apply_edits(text_b, &edits_b);
    let result_c = apply_edits(text_c, &edits_c);

    assert!(
        result_a.contains("private function calculate(): void {}"),
        "Listener private method should be renamed; got:\n{}",
        result_a
    );
    assert!(
        result_a.contains("$this->calculate()"),
        "Listener self-call should be renamed; got:\n{}",
        result_a
    );
    assert!(
        result_b.contains("public function recalculate(): void {}"),
        "Unrelated class declaration should stay unchanged; got:\n{}",
        result_b
    );
    assert!(
        result_c.contains("$unknown->recalculate()"),
        "Unknown receiver call should stay unchanged; got:\n{}",
        result_c
    );
    assert!(
        result_c.contains("$service->recalculate()"),
        "Unrelated typed receiver call should stay unchanged; got:\n{}",
        result_c
    );
}

#[tokio::test]
async fn rename_method_on_implementation_is_refused_instead_of_breaking_the_interface() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "interface Recalculates {\n",
        "    public function recalculate(): void;\n",
        "}\n",
        "class Listener implements Recalculates {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
        "class Worker implements Recalculates {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
        "function demo(Listener $listener, Worker $worker): void {\n",
        "    $listener->recalculate();\n",
        "    $worker->recalculate();\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // From the implementation's declaration and from a call on it.
    for (line, character) in [(5, 20), (11, 17)] {
        let refusal = rename_result(&backend, &uri, line, character, "calculate")
            .await
            .expect_err("renaming one implementation would break the interface");
        assert!(
            refusal.contains("`Listener`") && refusal.contains("`Recalculates::recalculate()`"),
            "the refusal should name the class and the contract; got: {refusal}"
        );
    }
}

#[tokio::test]
async fn rename_interface_method_updates_implementations_and_calls() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "interface Recalculates {\n",
        "    public function recalculate(): void;\n",
        "}\n",
        "class Listener implements Recalculates {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
        "class Worker implements Recalculates {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
        "function demo(Recalculates $item, Listener $listener, Worker $worker): void {\n",
        "    $item->recalculate();\n",
        "    $listener->recalculate();\n",
        "    $worker->recalculate();\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let edit = rename(&backend, &uri, 2, 20, "calculate").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    assert!(
        result.contains("interface Recalculates {\n    public function calculate(): void;"),
        "Interface declaration should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains(
            "class Listener implements Recalculates {\n    public function calculate(): void {}"
        ),
        "First implementation should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains(
            "class Worker implements Recalculates {\n    public function calculate(): void {}"
        ),
        "Second implementation should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains("$item->calculate()"),
        "Interface-typed call should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains("$listener->calculate()"),
        "Listener call should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains("$worker->calculate()"),
        "Worker call should be renamed; got:\n{}",
        result
    );
}

#[tokio::test]
async fn rename_child_override_stays_on_child_branch() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class BaseListener {\n",
        "    protected function recalculate(): void {}\n",
        "}\n",
        "class InvoiceListener extends BaseListener {\n",
        "    protected function recalculate(): void {\n",
        "        $this->recalculate();\n",
        "    }\n",
        "}\n",
        "class OrderListener extends BaseListener {\n",
        "    protected function recalculate(): void {\n",
        "        $this->recalculate();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let edit = rename(&backend, &uri, 5, 24, "calculate").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    assert!(
        result.contains("class InvoiceListener extends BaseListener {\n    protected function calculate(): void {\n        $this->calculate();"),
        "Child override should be renamed with its self-call; got:\n{}",
        result
    );
    assert!(
        result.contains("class BaseListener {\n    protected function recalculate(): void {}"),
        "Parent declaration should remain unchanged; got:\n{}",
        result
    );
    assert!(
        result.contains("class OrderListener extends BaseListener {\n    protected function recalculate(): void {\n        $this->recalculate();"),
        "Sibling override branch should remain unchanged; got:\n{}",
        result
    );
}

#[tokio::test]
async fn rename_parent_method_updates_overrides_and_subclass_calls() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class BaseJob {\n",
        "    protected function recalculate(): void {}\n",
        "}\n",
        "class ChildJob extends BaseJob {\n",
        "    protected function recalculate(): void {\n",
        "        $this->recalculate();\n",
        "    }\n",
        "    public function run(): void {\n",
        "        $this->recalculate();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let edit = rename(&backend, &uri, 2, 24, "calculate").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    assert!(
        result.contains("class BaseJob {\n    protected function calculate(): void {}"),
        "Parent declaration should be renamed; got:\n{}",
        result
    );
    assert!(
        result.contains("class ChildJob extends BaseJob {\n    protected function calculate(): void {\n        $this->calculate();\n    }\n    public function run(): void {\n        $this->calculate();"),
        "Override and subclass calls should be renamed; got:\n{}",
        result
    );
}

#[tokio::test]
async fn rename_method_includes_inherited_class() {
    // Renaming a method on a parent class should also rename it on
    // accesses through a child class.
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                    // L0
        "class Base {\n",                             // L1
        "    public function run(): void {}\n",       // L2
        "}\n",                                        // L3
        "class Child extends Base {}\n",              // L4
        "function demo(Base $b, Child $c): void {\n", // L5
        "    $b->run();\n",                           // L6
        "    $c->run();\n",                           // L7
        "}\n",                                        // L8
    );

    open_php(&backend, &uri, text).await;

    // Rename run() from $b->run() (line 6, col 10).
    let edit = rename(&backend, &uri, 6, 10, "execute").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    // Both $b->run() and $c->run() should be renamed (Child extends Base).
    assert!(
        result.contains("$b->execute()"),
        "$b->run() should become $b->execute(); got:\n{}",
        result
    );
    assert!(
        result.contains("$c->execute()"),
        "$c->run() should become $c->execute() (inherited); got:\n{}",
        result
    );
}

#[tokio::test]
async fn rename_static_method_does_not_leak_to_unrelated_class() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // L0
        "class Alpha {\n",                                // L1
        "    public static function create(): void {}\n", // L2
        "}\n",                                            // L3
        "class Beta {\n",                                 // L4
        "    public static function create(): void {}\n", // L5
        "}\n",                                            // L6
        "function demo(): void {\n",                      // L7
        "    Alpha::create();\n",                         // L8
        "    Beta::create();\n",                          // L9
        "}\n",                                            // L10
    );

    open_php(&backend, &uri, text).await;

    // Rename create() from Alpha::create() call (line 8, col 12).
    // "    Alpha::create();"
    //             ^ col 11
    let edit = rename(&backend, &uri, 8, 12, "make").await;
    assert!(edit.is_some(), "Rename should produce edits");

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    // Alpha::create should be renamed.
    assert!(
        result.contains("Alpha::make()"),
        "Alpha::create() should become Alpha::make(); got:\n{}",
        result
    );

    // Beta::create must NOT be renamed.
    assert!(
        result.contains("Beta::create()"),
        "Beta::create() should remain unchanged; got:\n{}",
        result
    );
}

// ─── Enum Case Rename ───────────────────────────────────────────────────────

#[tokio::test]
async fn prepare_rename_enum_case_at_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // 0
        "enum TaskType: int {\n",                  // 1
        "    case Task  = 1;\n",                   // 2
        "    case Issue = 2;\n",                   // 3
        "    public function isIssue(): bool {\n", // 4
        "        return $this === self::Issue;\n", // 5
        "    }\n",                                 // 6
        "}\n",                                     // 7
    );

    open_php(&backend, &uri, text).await;

    // Cursor on `Issue` in `case Issue = 2;` (line 3, col 9)
    let result = prepare_rename(&backend, &uri, 3, 9).await;
    assert!(
        result.is_some(),
        "prepare_rename should succeed on enum case declaration"
    );

    if let Some(PrepareRenameResult::PrepareRenamePlaceholder(PrepareRenamePlaceholder {
        placeholder,
        ..
    })) = result
    {
        assert_eq!(
            placeholder, "Issue",
            "Placeholder should be the enum case name"
        );
    } else {
        panic!("Expected PrepareRenamePlaceholder, got {:?}", result);
    }
}

#[tokio::test]
async fn prepare_rename_enum_case_at_reference() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // 0
        "enum TaskType: int {\n",                  // 1
        "    case Task  = 1;\n",                   // 2
        "    case Issue = 2;\n",                   // 3
        "    public function isIssue(): bool {\n", // 4
        "        return $this === self::Issue;\n", // 5
        "    }\n",                                 // 6
        "}\n",                                     // 7
    );

    open_php(&backend, &uri, text).await;

    // Cursor on `Issue` in `self::Issue` (line 5, col 36)
    let result = prepare_rename(&backend, &uri, 5, 36).await;
    assert!(
        result.is_some(),
        "prepare_rename should succeed on enum case reference"
    );

    if let Some(PrepareRenameResult::PrepareRenamePlaceholder(PrepareRenamePlaceholder {
        placeholder,
        ..
    })) = result
    {
        assert_eq!(
            placeholder, "Issue",
            "Placeholder should be the enum case name"
        );
    } else {
        panic!("Expected PrepareRenamePlaceholder, got {:?}", result);
    }
}

#[tokio::test]
async fn rename_enum_case_from_declaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // 0
        "enum TaskType: int {\n",                  // 1
        "    case Task  = 1;\n",                   // 2
        "    case Issue = 2;\n",                   // 3
        "    public function isIssue(): bool {\n", // 4
        "        return $this === self::Issue;\n", // 5
        "    }\n",                                 // 6
        "}\n",                                     // 7
    );

    open_php(&backend, &uri, text).await;

    // Rename `Issue` from its declaration site (line 3, col 9)
    let edit = rename(&backend, &uri, 3, 9, "Ticket").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for enum case rename from declaration"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    // Should have at least 2 edits: the declaration + the self::Issue reference
    assert!(
        file_edits.len() >= 2,
        "Expected at least 2 edits for Issue → Ticket, got {}",
        file_edits.len()
    );

    for te in &file_edits {
        assert_eq!(te.new_text, "Ticket");
    }

    let result = apply_edits(text, &file_edits);
    assert!(
        result.contains("case Ticket"),
        "Declaration should be renamed: {}",
        result
    );
    assert!(
        result.contains("self::Ticket"),
        "Reference should be renamed: {}",
        result
    );
    assert!(
        !result.contains("case Issue"),
        "Old declaration should not remain: {}",
        result
    );
    assert!(
        !result.contains("self::Issue"),
        "Old reference should not remain: {}",
        result
    );
}

#[tokio::test]
async fn rename_enum_case_from_reference() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // 0
        "enum TaskType: int {\n",                  // 1
        "    case Task  = 1;\n",                   // 2
        "    case Issue = 2;\n",                   // 3
        "    public function isIssue(): bool {\n", // 4
        "        return $this === self::Issue;\n", // 5
        "    }\n",                                 // 6
        "}\n",                                     // 7
    );

    open_php(&backend, &uri, text).await;

    // Rename `Issue` from a reference site: `self::Issue` (line 5, col 36)
    let edit = rename(&backend, &uri, 5, 36, "Ticket").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for enum case rename from reference"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    assert!(
        file_edits.len() >= 2,
        "Expected at least 2 edits for Issue → Ticket, got {}",
        file_edits.len()
    );

    for te in &file_edits {
        assert_eq!(te.new_text, "Ticket");
    }

    let result = apply_edits(text, &file_edits);
    assert!(
        result.contains("case Ticket"),
        "Declaration should be renamed: {}",
        result
    );
    assert!(
        result.contains("self::Ticket"),
        "Reference should be renamed: {}",
        result
    );
}

#[tokio::test]
async fn rename_enum_case_does_not_affect_other_cases() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // 0
        "enum TaskType: int {\n",                  // 1
        "    case Task  = 1;\n",                   // 2
        "    case Issue = 2;\n",                   // 3
        "    public function isIssue(): bool {\n", // 4
        "        return $this === self::Issue;\n", // 5
        "    }\n",                                 // 6
        "    public function isTask(): bool {\n",  // 7
        "        return $this === self::Task;\n",  // 8
        "    }\n",                                 // 9
        "}\n",                                     // 10
    );

    open_php(&backend, &uri, text).await;

    // Rename `Issue` from declaration (line 3, col 9)
    let edit = rename(&backend, &uri, 3, 9, "Ticket").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for enum case rename"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    let result = apply_edits(text, &file_edits);

    // `Task` case should remain untouched
    assert!(
        result.contains("case Task"),
        "Other enum case 'Task' should not be affected: {}",
        result
    );
    assert!(
        result.contains("self::Task"),
        "Other enum case reference 'self::Task' should not be affected: {}",
        result
    );
}

#[tokio::test]
async fn rename_unit_enum_case() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                   // 0
        "enum Color {\n",            // 1
        "    case Red;\n",           // 2
        "    case Blue;\n",          // 3
        "}\n",                       // 4
        "function demo(): void {\n", // 5
        "    $c = Color::Red;\n",    // 6
        "}\n",                       // 7
    );

    open_php(&backend, &uri, text).await;

    // Rename `Red` from declaration (line 2, col 9)
    let edit = rename(&backend, &uri, 2, 9, "Crimson").await;
    assert!(
        edit.is_some(),
        "Expected a workspace edit for unit enum case rename"
    );

    let file_edits = edits_for_uri(&edit.unwrap(), &uri);
    assert!(
        file_edits.len() >= 2,
        "Expected at least 2 edits for Red → Crimson, got {}",
        file_edits.len()
    );

    for te in &file_edits {
        assert_eq!(te.new_text, "Crimson");
    }

    let result = apply_edits(text, &file_edits);
    assert!(
        result.contains("case Crimson"),
        "Declaration should be renamed: {}",
        result
    );
    assert!(
        result.contains("Color::Crimson"),
        "Reference should be renamed: {}",
        result
    );
}

// ─── Eloquent magic members ─────────────────────────────────────────────────

#[cfg(feature = "laravel")]
const ELOQUENT_MODEL: &str = r#"<?php
namespace Illuminate\Database\Eloquent {
    abstract class Model {}
}
namespace App {
    use Illuminate\Database\Eloquent\Model;
    class Author extends Model {
        public function scopeActive($query): void {}
        public function getDisplayNameAttribute(): string { return ''; }
        public function posts(): \Illuminate\Database\Eloquent\Relations\HasMany {}
    }
}
"#;

#[cfg(feature = "laravel")]
const ELOQUENT_USAGE: &str = r#"<?php
namespace App;
function show(Author $author): void {
    Author::active();
    echo $author->display_name;
    $author->posts()->count();
    echo count($author->posts);
}
"#;

/// Open the model and a file that uses it, returning both URIs.
#[cfg(feature = "laravel")]
async fn open_eloquent_files(backend: &phpantom_lsp::Backend) -> (Uri, Uri) {
    let model_uri = Uri::parse("file:///Author.php").unwrap();
    let usage_uri = Uri::parse("file:///usage.php").unwrap();
    open_php(backend, &model_uri, ELOQUENT_MODEL).await;
    open_php(backend, &usage_uri, ELOQUENT_USAGE).await;
    (model_uri, usage_uri)
}

#[cfg(feature = "laravel")]
#[tokio::test]
async fn renaming_a_scope_renames_its_calls_under_the_scope_name() {
    let backend = create_test_backend();
    let (uri, usage_uri) = open_eloquent_files(&backend).await;

    let (line, character) = line_char_of(ELOQUENT_MODEL, "scopeActive");
    let edit = rename(&backend, &uri, line, character + 1, "scopeRecent")
        .await
        .expect("expected a scope rename");
    let result = apply_edits(ELOQUENT_MODEL, &edits_for_uri(&edit, &uri));
    assert!(result.contains("function scopeRecent($query)"), "{result}");
    let usage = apply_edits(ELOQUENT_USAGE, &edits_for_uri(&edit, &usage_uri));
    assert!(usage.contains("Author::recent();"), "{usage}");
}

#[cfg(feature = "laravel")]
#[tokio::test]
async fn renaming_an_accessor_renames_its_property_reads() {
    let backend = create_test_backend();
    let (uri, usage_uri) = open_eloquent_files(&backend).await;

    let (line, character) = line_char_of(ELOQUENT_MODEL, "getDisplayNameAttribute");
    let edit = rename(&backend, &uri, line, character + 1, "getFullNameAttribute")
        .await
        .expect("expected an accessor rename");
    let result = apply_edits(ELOQUENT_MODEL, &edits_for_uri(&edit, &uri));
    assert!(
        result.contains("function getFullNameAttribute()"),
        "{result}"
    );
    let usage = apply_edits(ELOQUENT_USAGE, &edits_for_uri(&edit, &usage_uri));
    assert!(usage.contains("$author->full_name;"), "{usage}");
}

#[cfg(feature = "laravel")]
#[tokio::test]
async fn renaming_a_relationship_renames_its_calls_and_property_reads() {
    let backend = create_test_backend();
    let (uri, usage_uri) = open_eloquent_files(&backend).await;

    let (line, character) = line_char_of(ELOQUENT_MODEL, "posts()");
    let edit = rename(&backend, &uri, line, character + 1, "articles")
        .await
        .expect("expected a relationship rename");
    let result = apply_edits(ELOQUENT_MODEL, &edits_for_uri(&edit, &uri));
    assert!(result.contains("function articles()"), "{result}");
    let usage = apply_edits(ELOQUENT_USAGE, &edits_for_uri(&edit, &usage_uri));
    assert!(usage.contains("$author->articles()->count();"), "{usage}");
    assert!(usage.contains("count($author->articles);"), "{usage}");
}

#[cfg(feature = "laravel")]
#[tokio::test]
async fn renaming_a_scope_out_of_its_convention_is_refused() {
    let backend = create_test_backend();
    let (uri, _) = open_eloquent_files(&backend).await;

    let (line, character) = line_char_of(ELOQUENT_MODEL, "scopeActive");
    let refusal = rename_result(&backend, &uri, line, character + 1, "recent")
        .await
        .expect_err("a scope renamed without its prefix strands its calls");
    assert!(refusal.contains("`active`"), "{refusal}");
}

// ─── CRLF line endings and multi-byte characters keep UTF-16 columns ────────

#[tokio::test]
async fn rename_method_on_crlf_file_with_multibyte_prefix_uses_utf16_columns() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///rename_crlf_utf16.php").unwrap();
    let usage_prefix = "$s = '😀é'; $f->";
    let text = format!(
        "<?php\r\nclass Foo {{\r\n    public function bar(): void {{}}\r\n}}\r\n$f = new Foo();\r\n{usage_prefix}bar();\r\n"
    );
    open_php(&backend, &uri, &text).await;

    let edit = rename(&backend, &uri, 2, 21, "baz")
        .await
        .expect("a workspace edit for the rename");
    let mut ranges: Vec<(u32, u32, u32)> = edits_for_uri(&edit, &uri)
        .iter()
        .map(|e| {
            (
                e.range.start.line,
                e.range.start.character,
                e.range.end.character,
            )
        })
        .collect();
    ranges.sort_unstable();
    let column = usage_prefix.encode_utf16().count() as u32;
    assert_eq!(ranges, vec![(2, 20, 23), (5, column, column + 3)]);
}

// ─── PHPUnit Metadata ───────────────────────────────────────────────────────

/// Renaming a data provider must carry the name its tests refer to it by,
/// or the rename silently breaks them.
#[tokio::test]
async fn rename_data_provider_updates_the_metadata_naming_it() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "use PHPUnit\\Framework\\Attributes\\DataProvider;\n",
        "final class PlaceholdersTest {\n",
        "    #[DataProvider('fitting')]\n",
        "    public function testFits(string $s): void {}\n",
        "    /** @dataProvider fitting */\n",
        "    public function testFitsAgain(string $s): void {}\n",
        "    public static function fitting(): iterable { yield ['a']; }\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "function fitting");
    let edit = rename(&backend, &uri, line, character + 10, "matching")
        .await
        .expect("expected a workspace edit");
    let renamed = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert_eq!(
        renamed,
        concat!(
            "<?php\n",
            "use PHPUnit\\Framework\\Attributes\\DataProvider;\n",
            "final class PlaceholdersTest {\n",
            "    #[DataProvider('matching')]\n",
            "    public function testFits(string $s): void {}\n",
            "    /** @dataProvider matching */\n",
            "    public function testFitsAgain(string $s): void {}\n",
            "    public static function matching(): iterable { yield ['a']; }\n",
            "}\n",
        )
    );
}

// ─── Codeception Metadata ───────────────────────────────────────────────────

/// Rename the method declared as `function {name}` in `text` to `new_name`
/// and return the text with the edits applied.
async fn renamed_declaration(text: &str, name: &str, new_name: &str) -> String {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, &format!("function {name}("));
    let edit = rename(&backend, &uri, line, character + 10, new_name)
        .await
        .expect("expected a workspace edit");
    apply_edits(text, &edits_for_uri(&edit, &uri))
}

/// Renaming a method a Cest runs around its tests must carry every name the
/// tests refer to it by, or the rename silently disconnects them.
#[tokio::test]
async fn rename_cest_hook_updates_the_metadata_naming_it() {
    let text = concat!(
        "<?php\n",
        "use Codeception\\Attribute\\After;\n",
        "use Codeception\\Attribute\\Before;\n",
        "final class SignupCest {\n",
        "    #[Before('openForm')]\n",
        "    #[After('closeForm', 'openForm')]\n",
        "    public function signUp($I): void {}\n",
        "    /** @before openForm */\n",
        "    public function signUpAgain($I): void {}\n",
        "    protected function openForm($I): void {}\n",
        "    protected function closeForm($I): void {}\n",
        "}\n",
    );
    assert_eq!(
        renamed_declaration(text, "openForm", "showForm").await,
        concat!(
            "<?php\n",
            "use Codeception\\Attribute\\After;\n",
            "use Codeception\\Attribute\\Before;\n",
            "final class SignupCest {\n",
            "    #[Before('showForm')]\n",
            "    #[After('closeForm', 'showForm')]\n",
            "    public function signUp($I): void {}\n",
            "    /** @before showForm */\n",
            "    public function signUpAgain($I): void {}\n",
            "    protected function showForm($I): void {}\n",
            "    protected function closeForm($I): void {}\n",
            "}\n",
        )
    );
}

/// Renaming a test carries the names and signatures other tests depend on
/// it by.
#[tokio::test]
async fn rename_cest_test_updates_the_dependencies_on_it() {
    let text = concat!(
        "<?php\n",
        "use Codeception\\Attribute\\Depends;\n",
        "final class SignupCest {\n",
        "    public function signUp($I): void {}\n",
        "    #[Depends('signUp')]\n",
        "    public function confirm($I): void {}\n",
        "}\n",
        "final class LoginCest {\n",
        "    #[Depends(SignupCest::class . ':signUp', 'SignupCest:signUp')]\n",
        "    public function logIn($I): void {}\n",
        "    /** @depends SignupCest:signUp */\n",
        "    public function logInAgain($I): void {}\n",
        "}\n",
    );
    assert_eq!(
        renamed_declaration(text, "signUp", "register").await,
        concat!(
            "<?php\n",
            "use Codeception\\Attribute\\Depends;\n",
            "final class SignupCest {\n",
            "    public function register($I): void {}\n",
            "    #[Depends('register')]\n",
            "    public function confirm($I): void {}\n",
            "}\n",
            "final class LoginCest {\n",
            "    #[Depends(SignupCest::class . ':register', 'SignupCest:register')]\n",
            "    public function logIn($I): void {}\n",
            "    /** @depends SignupCest:register */\n",
            "    public function logInAgain($I): void {}\n",
            "}\n",
        )
    );
}

/// Renaming a data provider carries every spelling Codeception names one
/// by, its own class's or another's.
#[tokio::test]
async fn rename_codeception_data_provider_updates_the_metadata_naming_it() {
    let text = concat!(
        "<?php\n",
        "use Codeception\\Attribute\\DataProvider;\n",
        "final class Rows {\n",
        "    public static function valid(): array { return [[1]]; }\n",
        "}\n",
        "final class FormCest {\n",
        "    #[DataProvider('Rows::valid')]\n",
        "    public function submit($I, $example): void {}\n",
        "    #[DataProvider(Rows::class . '::valid')]\n",
        "    public function submitAgain($I, $example): void {}\n",
        "}\n",
    );
    assert_eq!(
        renamed_declaration(text, "valid", "accepted").await,
        concat!(
            "<?php\n",
            "use Codeception\\Attribute\\DataProvider;\n",
            "final class Rows {\n",
            "    public static function accepted(): array { return [[1]]; }\n",
            "}\n",
            "final class FormCest {\n",
            "    #[DataProvider('Rows::accepted')]\n",
            "    public function submit($I, $example): void {}\n",
            "    #[DataProvider(Rows::class . '::accepted')]\n",
            "    public function submitAgain($I, $example): void {}\n",
            "}\n",
        )
    );
}

// ─── Methods another type requires ──────────────────────────────────────────

/// Line and character of `sub` inside the first occurrence of `needle`.
fn position_in(text: &str, needle: &str, sub: &str) -> (u32, u32) {
    let (line, character) = line_char_of(text, needle);
    (line, character + needle.find(sub).unwrap() as u32)
}

/// Open `text` as the only file and rename the `sub` inside `needle`,
/// returning the refusal.
async fn refusal_for(text: &str, needle: &str, sub: &str, new_name: &str) -> String {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, text).await;
    let (line, character) = position_in(text, needle, sub);
    match rename_result(&backend, &uri, line, character, new_name).await {
        Err(refusal) => refusal,
        Ok(edit) => panic!(
            "renaming {sub:?} in {needle:?} should be refused; it was renamed to:\n{}",
            edit.map(|e| apply_edits(text, &edits_for_uri(&e, &uri)))
                .unwrap_or_default()
        ),
    }
}

/// Open `text` as the only file and rename the `sub` inside `needle`,
/// returning the text with the edits applied.
async fn renamed_text(text: &str, needle: &str, sub: &str, new_name: &str) -> String {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, text).await;
    let (line, character) = position_in(text, needle, sub);
    let edit = rename(&backend, &uri, line, character, new_name)
        .await
        .expect("expected a rename");
    apply_edits(text, &edits_for_uri(&edit, &uri))
}

const GREETERS: &str = concat!(
    "<?php\n",
    "interface Greeting { public function greet(): string; }\n",
    "class Greeter implements Greeting {\n",
    "    public function greet(): string { return 'hello'; }\n",
    "}\n",
    "class OtherGreeter implements Greeting {\n",
    "    public function greet(): string { return 'other'; }\n",
    "}\n",
    "$a = new Greeter(); $a->greet();\n",
    "$b = new OtherGreeter(); $b->greet();\n",
    "function greetAny(Greeting $g): string { return $g->greet(); }\n",
);

#[tokio::test]
async fn renaming_an_implementation_from_its_declaration_is_refused() {
    let refusal = refusal_for(
        GREETERS,
        "function greet(): string { return 'hello'",
        "greet",
        "greetAll",
    )
    .await;
    assert!(
        refusal.contains("`Greeter`") && refusal.contains("`Greeting::greet()`"),
        "{refusal}"
    );
}

#[tokio::test]
async fn renaming_an_implementation_from_a_call_on_it_is_refused() {
    for needle in ["$a->greet", "$b->greet"] {
        let refusal = refusal_for(GREETERS, needle, "greet", "greetAll").await;
        assert!(refusal.contains("`Greeting::greet()`"), "{refusal}");
    }
}

#[tokio::test]
async fn renaming_the_interface_method_renames_the_whole_contract() {
    let expected = GREETERS.replace("greet()", "greetAll()");
    for (needle, sub) in [
        ("interface Greeting { public function greet", "greet"),
        ("$g->greet", "greet"),
    ] {
        assert_eq!(
            renamed_text(GREETERS, needle, sub, "greetAll").await,
            expected,
            "renaming from {needle:?}"
        );
    }
}

#[tokio::test]
async fn renaming_the_only_implementation_is_refused() {
    let text = concat!(
        "<?php\n",
        "interface Greeting { public function greet(): string; }\n",
        "class Greeter implements Greeting {\n",
        "    public function greet(): string { return 'hello'; }\n",
        "}\n",
    );
    let refusal = refusal_for(text, "function greet(): string {", "greet", "greetAll").await;
    assert!(refusal.contains("`Greeting::greet()`"), "{refusal}");
}

#[tokio::test]
async fn renaming_a_static_implementation_is_refused() {
    let text = concat!(
        "<?php\n",
        "interface Factory { public static function make(): static; }\n",
        "final class Widget implements Factory {\n",
        "    public static function make(): static { return new static(); }\n",
        "}\n",
        "Widget::make();\n",
    );
    for needle in ["function make(): static {", "Widget::make"] {
        let refusal = refusal_for(text, needle, "make", "build").await;
        assert!(refusal.contains("`Factory::make()`"), "{refusal}");
    }
}

#[tokio::test]
async fn renaming_an_implementation_is_refused_whatever_the_case_it_is_spelled_in() {
    let text = concat!(
        "<?php\n",
        "interface Greeting { public function greet(): string; }\n",
        "class Greeter implements Greeting {\n",
        "    public function GREET(): string { return 'hello'; }\n",
        "}\n",
    );
    let refusal = refusal_for(text, "function GREET", "GREET", "greetAll").await;
    assert!(refusal.contains("`Greeting::greet()`"), "{refusal}");
}

#[tokio::test]
async fn renaming_an_enum_implementation_is_refused() {
    let text = concat!(
        "<?php\n",
        "interface HasLabel { public function label(): string; }\n",
        "enum Suit: string implements HasLabel {\n",
        "    case Hearts = 'H';\n",
        "    public function label(): string { return 'hearts'; }\n",
        "}\n",
    );
    let refusal = refusal_for(text, "function label(): string {", "label", "title").await;
    assert!(
        refusal.contains("`Suit`") && refusal.contains("`HasLabel::label()`"),
        "{refusal}"
    );
}

#[tokio::test]
async fn a_contract_inherited_through_an_interface_is_kept() {
    let text = concat!(
        "<?php\n",
        "interface Named { public function name(): string; }\n",
        "interface Labelled extends Named { public function name(): string; }\n",
        "class Tag implements Labelled {\n",
        "    public function name(): string { return 'tag'; }\n",
        "}\n",
    );
    // Each step up the chain names the next contract to rename instead.
    for (needle, contract) in [
        ("function name(): string { return", "`Labelled::name()`"),
        (
            "Labelled extends Named { public function name",
            "`Named::name()`",
        ),
    ] {
        let refusal = refusal_for(text, needle, "name", "title").await;
        assert!(refusal.contains(contract), "{refusal}");
    }
    assert_eq!(
        renamed_text(
            text,
            "interface Named { public function name",
            "name",
            "title"
        )
        .await,
        text.replace("name()", "title()"),
    );
}

#[tokio::test]
async fn a_contract_from_an_interface_the_parent_implements_is_kept() {
    let text = concat!(
        "<?php\n",
        "interface Named { public function name(): string; }\n",
        "abstract class Base implements Named {}\n",
        "class Tag extends Base {\n",
        "    public function name(): string { return 'tag'; }\n",
        "}\n",
    );
    let refusal = refusal_for(text, "function name(): string {", "name", "title").await;
    assert!(refusal.contains("`Named::name()`"), "{refusal}");
}

#[tokio::test]
async fn renaming_from_one_of_two_interfaces_requiring_the_method_is_refused() {
    let text = concat!(
        "<?php\n",
        "interface Reader { public function close(): void; }\n",
        "interface Writer { public function close(): void; }\n",
        "class Stream implements Reader, Writer {\n",
        "    public function close(): void {}\n",
        "}\n",
    );
    let refusal = refusal_for(text, "Reader { public function close", "close", "shutdown").await;
    assert!(
        refusal.contains("`Stream`") && refusal.contains("`Writer::close()`"),
        "{refusal}"
    );
}

#[tokio::test]
async fn an_abstract_parent_method_is_kept() {
    let text = concat!(
        "<?php\n",
        "abstract class Shape { abstract public function area(): float; }\n",
        "class Square extends Shape {\n",
        "    public function area(): float { return 1.0; }\n",
        "}\n",
        "(new Square())->area();\n",
    );
    for needle in ["function area(): float {", "->area"] {
        let refusal = refusal_for(text, needle, "area", "surface").await;
        assert!(
            refusal.contains("`Square`") && refusal.contains("`Shape::area()`"),
            "{refusal}"
        );
    }
    assert_eq!(
        renamed_text(text, "abstract public function area", "area", "surface").await,
        text.replace("area()", "surface()"),
    );
}

#[tokio::test]
async fn an_abstract_trait_method_is_kept() {
    let text = concat!(
        "<?php\n",
        "trait Greets { abstract public function greet(): string; }\n",
        "class Greeter {\n",
        "    use Greets;\n",
        "    public function greet(): string { return 'hello'; }\n",
        "}\n",
    );
    let refusal = refusal_for(text, "function greet(): string {", "greet", "greetAll").await;
    assert!(refusal.contains("`Greets::greet()`"), "{refusal}");
}

#[tokio::test]
async fn a_parent_method_another_class_implements_an_interface_with_is_kept() {
    let text = concat!(
        "<?php\n",
        "interface Greeting { public function greet(): string; }\n",
        "class Base { public function greet(): string { return 'hi'; } }\n",
        "class Greeter extends Base implements Greeting {}\n",
    );
    let refusal = refusal_for(text, "Base { public function greet", "greet", "greetAll").await;
    assert!(
        refusal.contains("`Greeter`") && refusal.contains("`Greeting::greet()`"),
        "{refusal}"
    );
}

#[tokio::test]
async fn an_override_whose_concrete_parent_still_implements_the_contract_is_renamed() {
    let text = concat!(
        "<?php\n",
        "interface Recalculates { public function recalculate(): void; }\n",
        "class BaseListener implements Recalculates {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
        "class InvoiceListener extends BaseListener {\n",
        "    public function recalculate(): void { parent::recalculate(); }\n",
        "}\n",
        "class OrderListener extends BaseListener {\n",
        "    public function recalculate(): void {}\n",
        "}\n",
    );
    assert_eq!(
        renamed_text(
            text,
            "function recalculate(): void { parent",
            "recalculate",
            "calculate"
        )
        .await,
        text.replace(
            "function recalculate(): void { parent",
            "function calculate(): void { parent"
        ),
    );
}

#[tokio::test]
async fn an_override_of_a_method_a_trait_still_provides_is_renamed() {
    let text = concat!(
        "<?php\n",
        "interface Greeting { public function greet(): string; }\n",
        "trait DefaultGreeting { public function greet(): string { return 'hi'; } }\n",
        "class Greeter implements Greeting {\n",
        "    use DefaultGreeting;\n",
        "    public function greet(): string { return 'hello'; }\n",
        "}\n",
    );
    assert_eq!(
        renamed_text(text, "greet(): string { return 'hello'", "greet", "shout").await,
        text.replace(
            "greet(): string { return 'hello'",
            "shout(): string { return 'hello'"
        ),
    );
}

#[tokio::test]
async fn a_same_named_method_on_an_unrelated_class_is_renamed_alone() {
    let text = format!(
        "{GREETERS}{}",
        concat!(
            "class Robot { public function greet(): string { return 'beep'; } }\n",
            "$r = new Robot(); $r->greet();\n",
        )
    );
    assert_eq!(
        renamed_text(&text, "$r->greet", "greet", "beep").await,
        text.replace(
            "Robot { public function greet",
            "Robot { public function beep"
        )
        .replace("$r->greet", "$r->beep"),
    );
}

const NAMED_TAG: &str = concat!(
    "<?php\n",
    "interface Named { public function name(): string; }\n",
    "class Tag implements Named {\n",
    "    const name = 'tag';\n",
    "    public string $name = 'tag';\n",
    "    public function name(): string { return self::name . $this->name; }\n",
    "}\n",
);

#[tokio::test]
async fn a_property_or_constant_named_like_a_required_method_is_not_refused() {
    for (needle, renamed) in [
        ("$name = 'tag'", "$label = 'tag';"),
        ("const name", "const label = 'tag';"),
    ] {
        let result = renamed_text(NAMED_TAG, needle, "name", "label").await;
        assert!(result.contains(renamed), "renaming {needle:?}: {result}");
    }
}

#[tokio::test]
async fn an_invalid_new_name_is_reported_before_the_contract() {
    let refusal = refusal_for(
        GREETERS,
        "function greet(): string { return 'hello'",
        "greet",
        "1greet",
    )
    .await;
    assert!(refusal.contains("not a valid PHP name"), "{refusal}");
}

#[tokio::test]
async fn a_contract_in_an_unopened_file_is_kept() {
    let greeter = "<?php\nnamespace App;\nclass Greeter implements Greeting\n{\n    public function greet(): string { return 'hello'; }\n}\n";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            (
                "src/Greeting.php",
                "<?php\nnamespace App;\ninterface Greeting\n{\n    public function greet(): string;\n}\n",
            ),
            ("src/Greeter.php", greeter),
        ],
        "src/Greeter.php",
    )
    .await;

    let (line, character) = position_in(greeter, "function greet", "greet");
    let refusal = rename_result(&backend, &uri, line, character, "greetAll")
        .await
        .expect_err("the interface in the unopened file still requires greet()");
    assert!(
        refusal.contains("`App\\Greeter`")
            && refusal.contains("Rename `App\\Greeting::greet()` instead"),
        "{refusal}"
    );
}

#[tokio::test]
async fn a_contract_from_a_dependency_is_kept() {
    let installed_json = r#"{"packages": [{
        "name": "acme/contracts",
        "version": "1.0.0",
        "install-path": "../acme/contracts",
        "autoload": {"psr-4": {"Acme\\": ""}}
    }]}"#;
    let handler = "<?php\nnamespace App;\nclass Handler implements \\Acme\\Handles\n{\n    public function handle(): void {}\n}\n";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            ("vendor/composer/installed.json", installed_json),
            (
                "vendor/acme/contracts/Handles.php",
                "<?php\nnamespace Acme;\ninterface Handles\n{\n    public function handle(): void;\n}\n",
            ),
            ("src/Handler.php", handler),
        ],
        "src/Handler.php",
    )
    .await;

    let (line, character) = position_in(handler, "function handle", "handle");
    let refusal = rename_result(&backend, &uri, line, character, "process")
        .await
        .expect_err("a dependency's interface still requires handle()");
    assert!(
        refusal.contains("`Acme\\Handles::handle()` is declared outside the project"),
        "{refusal}"
    );
}

/// A contract declared in a package that `[indexing] include` names is the
/// project's own, so the refusal points at renaming the contract instead
/// of calling it foreign.
#[tokio::test]
async fn a_contract_from_an_included_dependency_names_the_contract_to_rename() {
    let installed_json = r#"{"packages": [{
        "name": "acme/contracts",
        "version": "1.0.0",
        "install-path": "../acme/contracts",
        "autoload": {"psr-4": {"Acme\\": ""}}
    }]}"#;
    let handler = "<?php\nnamespace App;\nclass Handler implements \\Acme\\Handles\n{\n    public function handle(): void {}\n}\n";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[
            (".phpantom.toml", "[indexing]\ninclude = [\"vendor/acme/contracts\"]\n"),
            ("vendor/composer/installed.json", installed_json),
            (
                "vendor/acme/contracts/Handles.php",
                "<?php\nnamespace Acme;\ninterface Handles\n{\n    public function handle(): void;\n}\n",
            ),
            ("src/Handler.php", handler),
        ],
        "src/Handler.php",
    )
    .await;

    let (line, character) = position_in(handler, "function handle", "handle");
    let refusal = rename_result(&backend, &uri, line, character, "process")
        .await
        .expect_err("the interface still requires handle()");
    assert!(
        refusal.contains("Rename `Acme\\Handles::handle()` instead"),
        "{refusal}"
    );
}

#[tokio::test]
async fn a_contract_from_the_standard_library_is_kept() {
    let text = concat!(
        "<?php\n",
        "class Point implements JsonSerializable {\n",
        "    public function jsonSerialize(): mixed { return []; }\n",
        "}\n",
    );
    let backend = create_test_backend_with_full_stubs();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, text).await;
    let (line, character) = position_in(text, "function jsonSerialize", "jsonSerialize");
    let refusal = rename_result(&backend, &uri, line, character, "toJson")
        .await
        .expect_err("JsonSerializable still requires jsonSerialize()");
    assert!(
        refusal.contains("`JsonSerializable::jsonSerialize()` is declared outside the project"),
        "{refusal}"
    );
}

#[tokio::test]
async fn renaming_a_trait_method_a_using_class_implements_with_is_refused() {
    let text = concat!(
        "<?php\n",
        "interface Greeting { public function greet(): string; }\n",
        "trait Greets { public function greet(): string { return 'x'; } }\n",
        "class Greeter implements Greeting { use Greets; }\n",
    );
    let refusal = refusal_for(text, "function greet(): string { return", "greet", "hello").await;
    assert!(
        refusal.contains("`Greeter`") && refusal.contains("`Greeting::greet()`"),
        "{refusal}"
    );
}

#[tokio::test]
async fn an_abstract_class_may_leave_a_requirement_open() {
    let text = concat!(
        "<?php\n",
        "abstract class Base { abstract public function run(): void; }\n",
        "abstract class Mid extends Base { public function run(): void {} }\n",
    );
    assert_eq!(
        renamed_text(text, "function run(): void {}", "run", "go").await,
        text.replace("function run(): void {}", "function go(): void {}"),
    );
}

#[tokio::test]
async fn a_private_parent_method_does_not_fulfil_the_contract() {
    let text = concat!(
        "<?php\n",
        "interface Greeting { public function greet(): string; }\n",
        "class Base { private function greet(): string { return 'b'; } }\n",
        "class Greeter extends Base implements Greeting {\n",
        "    public function greet(): string { return 'g'; }\n",
        "}\n",
    );
    let refusal = refusal_for(
        text,
        "public function greet(): string { return 'g'",
        "greet",
        "hello",
    )
    .await;
    assert!(refusal.contains("`Greeting::greet()`"), "{refusal}");
}

#[tokio::test]
async fn prepare_rename_refuses_an_implementation_before_asking_for_a_name() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    open_php(&backend, &uri, GREETERS).await;
    let (line, character) = position_in(
        GREETERS,
        "function greet(): string { return 'hello'",
        "greet",
    );
    let params = TextDocumentPositionParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        position: Position { line, character },
    };
    let refusal = backend
        .prepare_rename(params)
        .await
        .expect_err("prepareRename should refuse");
    assert!(
        refusal.message.contains("`Greeting::greet()`"),
        "{refusal:?}"
    );

    let (line, character) = position_in(
        GREETERS,
        "interface Greeting { public function greet",
        "greet",
    );
    assert!(
        prepare_rename(&backend, &uri, line, character)
            .await
            .is_some()
    );
}

// ─── Constants versus same-named methods and properties ─────────────────────

const TAG: &str = concat!(
    "<?php\n",
    "class Tag {\n",
    "    const name = 'tag';\n",
    "    public string $name = 'tag';\n",
    "    public function name(): string {\n",
    "        return self::name . $this->name . $this->name();\n",
    "    }\n",
    "}\n",
    "echo Tag::name;\n",
);

#[tokio::test]
async fn renaming_a_constant_leaves_a_same_named_method_and_property_alone() {
    let expected = TAG
        .replace("const name", "const label")
        .replace("self::name", "self::label")
        .replace("Tag::name", "Tag::label");
    for needle in ["const name", "self::name", "Tag::name"] {
        assert_eq!(
            renamed_text(TAG, needle, "name", "label").await,
            expected,
            "renaming from {needle:?}"
        );
    }
}

#[tokio::test]
async fn renaming_a_method_or_property_leaves_a_same_named_constant_alone() {
    for needle in ["function name", "$this->name()", "$name = 'tag'"] {
        let renamed = renamed_text(TAG, needle, "name", "label").await;
        for constant in ["const name", "self::name", "Tag::name"] {
            assert!(
                renamed.contains(constant),
                "renaming from {needle:?} touched {constant:?}:\n{renamed}"
            );
        }
    }
}

#[tokio::test]
async fn renaming_a_static_property_or_a_constant_leaves_the_other_alone() {
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    const path = '/etc';\n",
        "    public static string $path = '/tmp';\n",
        "}\n",
        "echo Config::path;\n",
        "echo Config::$path;\n",
    );
    assert_eq!(
        renamed_text(text, "Config::path", "path", "root").await,
        text.replace("const path", "const root")
            .replace("Config::path", "Config::root"),
    );
    assert_eq!(
        renamed_text(text, "Config::$path", "path", "root").await,
        text.replace("$path", "$root"),
    );
}

#[tokio::test]
async fn renaming_an_enum_case_leaves_a_same_named_static_method_alone() {
    let text = concat!(
        "<?php\n",
        "enum Suit {\n",
        "    case Hearts;\n",
        "    public static function Hearts(): self { return self::Hearts; }\n",
        "}\n",
        "Suit::Hearts();\n",
        "$s = Suit::Hearts;\n",
    );
    assert_eq!(
        renamed_text(text, "case Hearts", "Hearts", "Spades").await,
        text.replace("case Hearts", "case Spades")
            .replace("self::Hearts", "self::Spades")
            .replace("$s = Suit::Hearts", "$s = Suit::Spades"),
    );
    assert_eq!(
        renamed_text(text, "function Hearts", "Hearts", "Deal").await,
        text.replace("function Hearts", "function Deal")
            .replace("Suit::Hearts()", "Suit::Deal()"),
    );
}

const ATTRIBUTE_WITH_PROMOTED_PARAMETER: &str = concat!(
    "<?php\n",
    "#[\\Attribute]\n",
    "class Foo {\n",
    "    public function __construct(public ?string $bar = null) {}\n",
    "}\n",
    "#[Foo(bar: 'hello')]\n",
    "class Baz {}\n",
    "function read(Foo $foo): ?string { return $foo->bar; }\n",
);

const ATTRIBUTE_WITH_PROMOTED_PARAMETER_RENAMED: &str = concat!(
    "<?php\n",
    "#[\\Attribute]\n",
    "class Foo {\n",
    "    public function __construct(public ?string $qux = null) {}\n",
    "}\n",
    "#[Foo(qux: 'hello')]\n",
    "class Baz {}\n",
    "function read(Foo $foo): ?string { return $foo->qux; }\n",
);

#[tokio::test]
async fn rename_promoted_property_renames_attribute_named_arguments() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = ATTRIBUTE_WITH_PROMOTED_PARAMETER;
    open_php(&backend, &uri, text).await;

    for needle in ["$bar", "bar:", "->bar"] {
        let (line, character) = line_char_of(text, needle);
        let edit = rename(&backend, &uri, line, character + 2, "qux")
            .await
            .unwrap_or_else(|| panic!("expected a rename edit from {needle:?}"));
        assert_eq!(
            apply_edits(text, &edits_for_uri(&edit, &uri)),
            ATTRIBUTE_WITH_PROMOTED_PARAMETER_RENAMED,
            "from {needle:?}"
        );
    }
}

#[tokio::test]
async fn rename_property_leaves_an_attribute_label_naming_a_plain_parameter() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "#[\\Attribute]\n",
        "class Route {\n",
        "    private string $path;\n",
        "    public function __construct(string $path) { $this->path = $path; }\n",
        "}\n",
        "#[Route(path: '/home')]\n",
        "class HomeController {}\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$path;");
    let edit = rename(&backend, &uri, line, character + 1, "target")
        .await
        .expect("expected a rename edit");
    assert_eq!(
        apply_edits(text, &edits_for_uri(&edit, &uri)),
        concat!(
            "<?php\n",
            "#[\\Attribute]\n",
            "class Route {\n",
            "    private string $target;\n",
            "    public function __construct(string $path) { $this->target = $path; }\n",
            "}\n",
            "#[Route(path: '/home')]\n",
            "class HomeController {}\n",
        ),
    );

    let (line, character) = line_char_of(text, "path:");
    let edit = rename(&backend, &uri, line, character + 1, "target")
        .await
        .expect("a label names the parameter it fills, so it renames with it");
    assert_eq!(
        apply_edits(text, &edits_for_uri(&edit, &uri)),
        concat!(
            "<?php\n",
            "#[\\Attribute]\n",
            "class Route {\n",
            "    private string $path;\n",
            "    public function __construct(string $target) { $this->path = $target; }\n",
            "}\n",
            "#[Route(target: '/home')]\n",
            "class HomeController {}\n",
        ),
        "the parameter, its uses, and the label move; the property of the same name does not",
    );
}

// ─── Named-argument labels ──────────────────────────────────────────────────

const LABELLED_STRUCT: &str = concat!(
    "<?php\n",
    "namespace App;\n",
    "\n",
    "class SelectField\n",
    "{\n",
    "    public function __construct(\n",
    "        public string $name = '',\n",
    "        public string $label = '',\n",
    "    ) {}\n",
    "}\n",
);

const LABELLED_USAGE: &str = concat!(
    "<?php\n",
    "namespace App;\n",
    "\n",
    "$a = new SelectField(\n",
    "    name: 'dashboard_template',\n",
    "    label: 'Client Dashboard Template',\n",
    ");\n",
    "$b = new SelectField();\n",
    "$b->name = 'dashboard_template';\n",
    "echo $b->name . $a->label;\n",
);

/// The label a constructor writes is the promoted property's name at the call
/// site, so renaming the property has to rewrite it — in every file that
/// spells it, not only the property accesses.
#[tokio::test]
async fn rename_promoted_property_renames_the_labels_at_the_calls() {
    let backend = create_test_backend();
    let class_uri = Uri::parse("file:///SelectField.php").unwrap();
    let usage_uri = Uri::parse("file:///usage.php").unwrap();
    open_php(&backend, &class_uri, LABELLED_STRUCT).await;
    open_php(&backend, &usage_uri, LABELLED_USAGE).await;

    let (line, character) = line_char_of(LABELLED_STRUCT, "$name");
    let edit = rename(&backend, &class_uri, line, character, "field")
        .await
        .unwrap();

    let usage_edits = edits_for_uri(&edit, &usage_uri);
    let updated = apply_edits(LABELLED_USAGE, &usage_edits);
    assert!(
        updated.contains("    field: 'dashboard_template',"),
        "the label at the constructor call follows the property, got:\n{updated}"
    );
    assert!(
        updated.contains("$b->field = 'dashboard_template';"),
        "the property access follows too, got:\n{updated}"
    );
    assert!(
        updated.contains("label: 'Client Dashboard Template',"),
        "the other property's label is untouched, got:\n{updated}"
    );
    assert!(
        updated.contains("echo $b->field . $a->label;"),
        "got:\n{updated}"
    );

    let class_edits = edits_for_uri(&edit, &class_uri);
    let updated_class = apply_edits(LABELLED_STRUCT, &class_edits);
    assert!(
        updated_class.contains("public string $field = ''"),
        "got:\n{updated_class}"
    );
}

/// Renaming can start at the label: the parameter it names, the property it
/// promotes, and every other spelling of that name all move together.
#[tokio::test]
async fn rename_a_promoted_property_from_a_label() {
    let backend = create_test_backend();
    let class_uri = Uri::parse("file:///SelectField.php").unwrap();
    let usage_uri = Uri::parse("file:///usage.php").unwrap();
    open_php(&backend, &class_uri, LABELLED_STRUCT).await;
    open_php(&backend, &usage_uri, LABELLED_USAGE).await;

    let (line, character) = line_char_of(LABELLED_USAGE, "name: 'dashboard_template'");
    let edit = rename(&backend, &usage_uri, line, character, "field")
        .await
        .expect("a label is renameable");

    let updated_class = apply_edits(LABELLED_STRUCT, &edits_for_uri(&edit, &class_uri));
    assert!(
        updated_class.contains("public string $field = ''"),
        "the declaration follows the label, got:\n{updated_class}"
    );
    let updated_usage = apply_edits(LABELLED_USAGE, &edits_for_uri(&edit, &usage_uri));
    assert!(
        updated_usage.contains("    field: 'dashboard_template',")
            && updated_usage.contains("$b->field = 'dashboard_template';"),
        "every spelling of the property follows, got:\n{updated_usage}"
    );
}

/// Prepare-rename offers the label itself as the text being replaced.
#[tokio::test]
async fn prepare_rename_of_a_label_offers_the_label() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///SelectField.php").unwrap();
    open_php(&backend, &uri, LABELLED_STRUCT).await;
    open_php(
        &backend,
        &Uri::parse("file:///usage.php").unwrap(),
        LABELLED_USAGE,
    )
    .await;

    let usage_uri = Uri::parse("file:///usage.php").unwrap();
    let (line, character) = line_char_of(LABELLED_USAGE, "name: 'dashboard_template'");
    let prepared = prepare_rename(&backend, &usage_uri, line, character)
        .await
        .expect("the label is renameable");
    let PrepareRenameResult::PrepareRenamePlaceholder(placeholder) = prepared else {
        panic!("expected a placeholder, got {prepared:?}");
    };
    assert_eq!(placeholder.placeholder, "name");
    assert_eq!(placeholder.range.start.character, character);
    assert_eq!(placeholder.range.end.character, character + 4);
}

/// A method parameter's name is written at the call site as a label too, so
/// renaming the parameter reaches the calls that pass it a value by name.
#[tokio::test]
async fn rename_a_method_parameter_renames_the_labels_at_the_calls() {
    let backend = create_test_backend();
    let class_uri = Uri::parse("file:///Renderer.php").unwrap();
    let usage_uri = Uri::parse("file:///render.php").unwrap();
    let class = concat!(
        "<?php\n",
        "namespace App;\n",
        "class Renderer\n",
        "{\n",
        "    public function render(string $field, int $count = 0): string\n",
        "    {\n",
        "        return $field . $count;\n",
        "    }\n",
        "}\n",
    );
    let usage = concat!(
        "<?php\n",
        "namespace App;\n",
        "function show(Renderer $renderer): string\n",
        "{\n",
        "    return $renderer->render(field: 'x', count: 2);\n",
        "}\n",
    );
    open_php(&backend, &class_uri, class).await;
    open_php(&backend, &usage_uri, usage).await;

    let (line, character) = line_char_of(class, "$field .");
    let edit = rename(&backend, &class_uri, line, character + 1, "$key")
        .await
        .unwrap();

    let updated_usage = apply_edits(usage, &edits_for_uri(&edit, &usage_uri));
    assert!(
        updated_usage.contains("render(key: 'x', count: 2)"),
        "the label follows the parameter, got:\n{updated_usage}"
    );
    let updated_class = apply_edits(class, &edits_for_uri(&edit, &class_uri));
    assert!(
        updated_class.contains("string $key") && updated_class.contains("return $key ."),
        "the declaration and its uses follow, got:\n{updated_class}"
    );
}

/// A closure that assigns a variable of the parameter's name, without
/// capturing it, holds a variable of its own, so renaming that variable
/// leaves the labels that fill the enclosing method's parameter alone.
/// A top-level variable is not the parameter of an interface method the same
/// file declares either.
#[tokio::test]
async fn rename_a_variable_that_shadows_a_parameter_leaves_its_labels() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///shadow.php").unwrap();
    let text = concat!(
        "<?php\n",
        "interface Shape { public function area(int $field): int; }\n",
        "class Renderer\n",
        "{\n",
        "    public function render(string $field): \\Closure\n",
        "    {\n",
        "        return function () { $field = 'inner'; return $field; };\n",
        "    }\n",
        "}\n",
        "function show(Renderer $renderer, Shape $shape): void\n",
        "{\n",
        "    $renderer->render(field: 'x');\n",
        "    $shape->area(field: 1);\n",
        "}\n",
        "$field = 1;\n",
        "echo $field;\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$field; };");
    let edit = rename(&backend, &uri, line, character + 1, "$other")
        .await
        .unwrap();
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert!(
        updated.contains("render(field: 'x')") && updated.contains("string $field)"),
        "the closure's own variable is not the method's parameter, got:\n{updated}"
    );

    let (line, character) = line_char_of(text, "echo $field");
    let edit = rename(&backend, &uri, line, character + 6, "$other")
        .await
        .unwrap();
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert!(
        updated.contains("area(field: 1)"),
        "a top-level variable is not an interface method's parameter, got:\n{updated}"
    );
}

/// A parameter of a body-less interface method is renamed from its own token,
/// and reaches the labels of the calls made through the interface.  A
/// constructor's parameter reaches the label a subclass passes through
/// `parent::__construct()` as well as the one a `new` writes.
#[tokio::test]
async fn rename_a_parameter_reaches_interface_and_parent_constructor_labels() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///bodyless.php").unwrap();
    let text = concat!(
        "<?php\n",
        "interface Shape { public function area(int $side): int; }\n",
        "class Base { public function __construct(string $title) {} }\n",
        "class Child extends Base {\n",
        "    public function __construct() { parent::__construct(title: 'x'); }\n",
        "}\n",
        "function show(Shape $shape): void\n",
        "{\n",
        "    $shape->area(side: 1);\n",
        "    new Base(title: 'y');\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$side)");
    let edit = rename(&backend, &uri, line, character + 1, "$edge")
        .await
        .unwrap();
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert!(
        updated.contains("int $edge)") && updated.contains("area(edge: 1)"),
        "got:\n{updated}"
    );

    let (line, character) = line_char_of(text, "$title)");
    let edit = rename(&backend, &uri, line, character + 1, "$heading")
        .await
        .unwrap();
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert!(
        updated.contains("parent::__construct(heading: 'x')")
            && updated.contains("new Base(heading: 'y')"),
        "got:\n{updated}"
    );
}

/// A property declared in the body and a same-named parameter the constructor
/// does not promote are two members: renaming the property leaves the label
/// that fills the parameter exactly as it is.
#[tokio::test]
async fn rename_property_leaves_a_label_that_names_an_unpromoted_parameter() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///Field.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Field\n",
        "{\n",
        "    public string $name;\n",
        "\n",
        "    public function __construct(string $name)\n",
        "    {\n",
        "        $this->name = $name;\n",
        "    }\n",
        "}\n",
        "\n",
        "$field = new Field(name: 'x');\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$name;");
    let edit = rename(&backend, &uri, line, character, "title")
        .await
        .unwrap();
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert!(
        updated.contains("$field = new Field(name: 'x');"),
        "the label fills the parameter, not the property, got:\n{updated}"
    );
    assert!(updated.contains("public string $title;"), "got:\n{updated}");
}

/// A name written in code is resolved by the rule for where it is written:
/// two classes that share a short name in different namespaces have promoted
/// properties of the same name, and renaming one must not touch the label
/// that fills the other.
#[tokio::test]
async fn a_label_rename_follows_the_class_the_name_resolves_to() {
    let backend = create_test_backend();
    let app_uri = Uri::parse("file:///AppField.php").unwrap();
    let global_uri = Uri::parse("file:///Field.php").unwrap();
    let app_use_uri = Uri::parse("file:///uses_app.php").unwrap();
    let global_use_uri = Uri::parse("file:///uses_global.php").unwrap();

    let app_class = concat!(
        "<?php\n",
        "namespace App;\n",
        "class Field { public function __construct(public string $name = '') {} }\n",
    );
    let global_class = concat!(
        "<?php\n",
        "class Field { public function __construct(public string $name = '') {} }\n",
    );
    let app_use = concat!(
        "<?php\n",
        "namespace App;\n",
        "$a = new Field(name: 'app');\n",
    );
    let global_use = concat!(
        "<?php\n",
        "namespace Other;\n",
        "use \\Field;\n",
        "$b = new Field(name: 'global');\n",
    );
    for (uri, text) in [
        (&app_uri, app_class),
        (&global_uri, global_class),
        (&app_use_uri, app_use),
        (&global_use_uri, global_use),
    ] {
        open_php(&backend, uri, text).await;
    }

    let (line, character) = line_char_of(app_class, "$name");
    let edit = rename(&backend, &app_uri, line, character, "title")
        .await
        .expect("a promoted property renames");

    assert!(
        apply_edits(app_use, &edits_for_uri(&edit, &app_use_uri)).contains("title: 'app'"),
        "the label that fills App\\Field's property follows"
    );
    let untouched_global_use = apply_edits(global_use, &edits_for_uri(&edit, &global_use_uri));
    assert!(
        untouched_global_use.contains("name: 'global'"),
        "the global class of the same short name keeps its own property:\n{untouched_global_use}"
    );
    assert!(
        edits_for_uri(&edit, &global_uri).is_empty(),
        "the global declaration is not part of this rename"
    );
}

/// An attribute is a constructor call written with `#[...]`, so the label it
/// writes names the promoted property the same way and follows its rename.
#[tokio::test]
async fn rename_promoted_property_renames_the_label_of_an_attribute() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///attribute_labels.php").unwrap();
    let text = concat!(
        "<?php\n",
        "#[Attribute]\n",
        "class Slug\n",
        "{\n",
        "    public function __construct(public string $value = '') {}\n",
        "}\n",
        "\n",
        "#[Slug(value: 'post')]\n",
        "class Page {}\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "$value");
    let edit = rename(&backend, &uri, line, character, "slug")
        .await
        .expect("a promoted property renames");
    let updated = apply_edits(text, &edits_for_uri(&edit, &uri));
    assert!(
        updated.contains("#[Slug(slug: 'post')]"),
        "the attribute's label follows, got:\n{updated}"
    );
    assert!(
        updated.contains("public string $slug = ''"),
        "got:\n{updated}"
    );
}

/// A label whose declaration the engine cannot show has no parameter for a
/// rename to start from: a built-in is described by an embedded stub, which
/// has no text to open, and a call of a closure value names no declaration at
/// all. Both decline, rather than entering rename mode to produce no edits.
#[tokio::test]
async fn prepare_rename_of_a_label_that_binds_no_declaration_declines() {
    let backend = create_test_backend_with_full_stubs();
    let uri = Uri::parse("file:///builtin_label_rename.php").unwrap();
    let text = concat!(
        "<?php\n",
        "$render = function (string $field): string { return $field; };\n",
        "$filtered = array_filter(array: [1, 2], callback: null);\n",
        "$render(field: 'x');\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = line_char_of(text, "array: [1, 2]");
    assert!(
        prepare_rename(&backend, &uri, line, character)
            .await
            .is_none(),
        "a label at a stub declaration has nothing to rename"
    );

    let (line, character) = line_char_of(text, "field: 'x'");
    assert!(
        prepare_rename(&backend, &uri, line, character)
            .await
            .is_none(),
        "a label at a call of a closure value names no declaration the engine reads"
    );
}

/// What renaming the symbol at the first `needle` to `new_name` makes of `text`.
async fn renamed(uri: &str, text: &str, needle: &str, new_name: &str) -> String {
    let backend = create_test_backend();
    let uri = Uri::parse(uri).unwrap();
    open_php(&backend, &uri, text).await;
    let before = &text[..text.find(needle).expect("the needle is in the text")];
    let line = before.matches('\n').count() as u32;
    let character = (before.len() - before.rfind('\n').map_or(0, |at| at + 1)) as u32;
    let edit = rename(&backend, &uri, line, character, new_name)
        .await
        .unwrap_or_else(|| panic!("no rename at {needle}"));
    apply_edits(text, &edits_for_uri(&edit, &uri))
}

/// An unqualified `@see name()` names the documented class's own member, so
/// it is renamed with the method, from the declaration and from the comment,
/// while a comment that names a function of that name stays with the function.
#[tokio::test]
async fn rename_method_renames_an_unqualified_see() {
    let text = r#"<?php
namespace App;

function total(): int { return 1; }

/** Adds up, see {@see total()}. */
class Order
{
    public function total(): int { return total(); }

    /** @see total() */
    public function tax(): int { return $this->total(); }
}

class Special extends Order
{
    /** Like {@see total()}. */
    public function rebate(): int { return 0; }
}

class Other
{
    /** @see total() */
    public function run(): int { return 0; }
}
"#;
    let method_renamed = text
        .replace("see {@see total()}", "see {@see sum()}")
        .replace("public function total()", "public function sum()")
        .replace(
            "@see total() */\n    public function tax",
            "@see sum() */\n    public function tax",
        )
        .replace("$this->total()", "$this->sum()")
        .replace("Like {@see total()}", "Like {@see sum()}");
    for needle in [
        "total(): int { return total",
        "total()}. */\nclass Order",
        "total() */\n    public function tax",
        "total()}. */\n    public function rebate",
    ] {
        assert_eq!(
            renamed("file:///own_see.php", text, needle, "sum").await,
            method_renamed,
            "started at {needle}"
        );
    }

    let function_renamed = text
        .replace(
            "function total(): int { return 1",
            "function sum(): int { return 1",
        )
        .replace("return total()", "return sum()")
        .replace(
            "@see total() */\n    public function run",
            "@see sum() */\n    public function run",
        );
    for needle in [
        "total(): int { return 1",
        "total() */\n    public function run",
    ] {
        assert_eq!(
            renamed("file:///own_see.php", text, needle, "sum").await,
            function_renamed,
            "started at {needle}"
        );
    }
}

/// A `@see` in a subclass's file follows a rename of the inherited method,
/// and one in an anonymous class the rename of its own.
#[tokio::test]
async fn rename_method_renames_an_unqualified_see_elsewhere() {
    let backend = create_test_backend();
    let base_uri = Uri::parse("file:///Base.php").unwrap();
    let base = "<?php\nclass Base\n{\n    public function total(): int { return 1; }\n}\n";
    let child_uri = Uri::parse("file:///Child.php").unwrap();
    let child = "<?php\n/** @see total() */\nclass Child extends Base {}\n";
    open_php(&backend, &base_uri, base).await;
    open_php(&backend, &child_uri, child).await;
    let (line, character) = line_char_of(base, "total");
    let edit = rename(&backend, &base_uri, line, character, "sum")
        .await
        .expect("the method renames");
    assert_eq!(
        apply_edits(child, &edits_for_uri(&edit, &child_uri)),
        child.replace("total", "sum")
    );

    let anonymous = "<?php\n$order = new class {\n    public function total(): int { return 1; }\n    /** @see total() */\n    public function tax(): int { return 0; }\n};\n";
    for needle in ["total(): int", "total() */"] {
        assert_eq!(
            renamed("file:///anonymous.php", anonymous, needle, "sum").await,
            anonymous.replace("total", "sum"),
            "started at {needle}"
        );
    }
}

/// `$this`, `self` and `static` inside an anonymous class are that class,
/// whatever class is written around it or before it in the file.
#[tokio::test]
async fn rename_method_of_an_anonymous_class_stays_with_that_class() {
    let text = r#"<?php
class First
{
    public function total(): int { return 1; }
}

class Outer
{
    public function total(): int { return 2; }

    public function make(): object
    {
        return new class($this->total()) {
            public function __construct(public int $start) {}
            public static function total(): int { return 3; }
            /** @see self::total() */
            public function tax(): int { return $this->total() + self::total() + static::total(); }
        };
    }
}
"#;
    let body = text.find("public static function").unwrap();
    let (around, inside) = text.split_at(body);
    let inner_renamed = format!("{around}{}", inside.replace("total", "sum"));
    for needle in [
        "total(): int { return 3",
        "total() */",
        "total() + self",
        "total() + static",
        "total(); }\n        };",
    ] {
        assert_eq!(
            renamed("file:///nested.php", text, needle, "sum").await,
            inner_renamed,
            "started at {needle}"
        );
    }

    let outer_renamed = text
        .replace("total(): int { return 2", "sum(): int { return 2")
        .replace("class($this->total())", "class($this->sum())");
    for needle in ["total(): int { return 2", "total()) {"] {
        assert_eq!(
            renamed("file:///nested.php", text, needle, "sum").await,
            outer_renamed,
            "started at {needle}"
        );
    }
    assert_eq!(
        renamed("file:///nested.php", text, "total(): int { return 1", "sum").await,
        text.replacen("total", "sum", 1)
    );
}

/// An anonymous class calls what it inherits, so a rename in the parent
/// reaches the calls in its body.
#[tokio::test]
async fn rename_inherited_method_reaches_an_anonymous_subclass() {
    let text = r#"<?php
class Base
{
    public function total(): int { return 1; }
}
$order = new class extends Base {
    public function tax(): int { return $this->total() + self::total() + parent::total(); }
};
"#;
    for needle in ["total(): int", "total() + self", "total() + parent"] {
        assert_eq!(
            renamed("file:///inherited.php", text, needle, "sum").await,
            text.replace("total", "sum"),
            "started at {needle}"
        );
    }
}

/// Anonymous classes that open at the same offset of two files are two
/// classes, as in two Laravel migrations.
#[tokio::test]
async fn rename_method_of_an_anonymous_class_leaves_other_files_alone() {
    let text = "<?php\nreturn new class {\n    public $rate = 1;\n    public function total(): int { return $this->rate; }\n    public function tax(): int { return $this->total(); }\n};\n";
    for (needle, name) in [
        ("total(): int", "total"),
        ("total(); }", "total"),
        ("rate = 1", "rate"),
        ("rate; }", "rate"),
    ] {
        for renamed_file in 0..2 {
            let backend = create_test_backend();
            let uris = ["file:///a.php", "file:///b.php"].map(|uri| Uri::parse(uri).unwrap());
            for uri in &uris {
                open_php(&backend, uri, text).await;
            }
            let (line, character) = line_char_of(text, needle);
            let edit = rename(&backend, &uris[renamed_file], line, character, "sum")
                .await
                .expect("the member renames");
            for (index, uri) in uris.iter().enumerate() {
                let expected = if index == renamed_file {
                    text.replace(name, "sum")
                } else {
                    text.to_string()
                };
                assert_eq!(
                    apply_edits(text, &edits_for_uri(&edit, uri)),
                    expected,
                    "{needle} of file {renamed_file}, in file {index}"
                );
            }
        }
    }
}

/// An anonymous class that implements an interface follows a rename of the
/// interface's method, and cannot drop the method itself.
#[tokio::test]
async fn rename_reaches_an_anonymous_implementation() {
    let text = r#"<?php
interface Priced { public function total(): int; }
$order = new class implements Priced {
    public function total(): int { return 1; }
    public function tax(): int { return $this->total(); }
};
"#;
    assert_eq!(
        renamed("file:///implementation.php", text, "total(): int;", "sum").await,
        text.replace("total", "sum")
    );

    let backend = create_test_backend();
    let uri = Uri::parse("file:///implementation.php").unwrap();
    open_php(&backend, &uri, text).await;
    for (needle, new_name, expected) in [
        (
            "total(): int {",
            "sum",
            "would leave `class@anonymous` without `Priced::total()`",
        ),
        (
            "tax(): int",
            "total",
            "`class@anonymous` already declares `class@anonymous::total()`",
        ),
    ] {
        let (line, character) = line_char_of(text, needle);
        let refusal = rename_result(&backend, &uri, line, character, new_name)
            .await
            .expect_err("the rename would break the class");
        assert!(refusal.contains(expected), "got: {refusal}");
    }
}

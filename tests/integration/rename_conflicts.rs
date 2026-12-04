//! A rename to a name that is already taken is refused, with a message
//! naming what holds it.

use crate::common::{
    create_test_backend, create_test_backend_with_full_stubs, line_char_of, open_php, rename_result,
};
use tower_lsp_server::gen_lsp_types::*;

/// Rename the first occurrence of `needle` (cursor one character in) and
/// return the refusal.
async fn refusal(text: &str, needle: &str, new_name: &str) -> String {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///conflict.php").unwrap();
    open_php(&backend, &uri, text).await;
    let (line, character) = line_char_of(text, needle);
    match rename_result(&backend, &uri, line, character + 1, new_name).await {
        Err(message) => message,
        Ok(edit) => panic!("renaming `{needle}` to `{new_name}` was not refused: {edit:?}"),
    }
}

/// Rename the first occurrence of `needle` and expect it to go through.
async fn accepted(text: &str, needle: &str, new_name: &str) {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///conflict.php").unwrap();
    open_php(&backend, &uri, text).await;
    let (line, character) = line_char_of(text, needle);
    let edit = rename_result(&backend, &uri, line, character + 1, new_name)
        .await
        .unwrap_or_else(|refusal| panic!("renaming `{needle}` was refused: {refusal}"));
    assert!(edit.is_some(), "renaming `{needle}` produced no edit");
}

// ─── Members ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn method_renamed_to_a_sibling_method() {
    let text = concat!(
        "<?php\n",
        "class Repo {\n",
        "    public function find() {}\n",
        "    public function load() {}\n",
        "}\n",
        "function demo(Repo $r) { $r->find(); }\n",
    );
    let message = refusal(text, "find()", "load").await;
    assert!(
        message.contains("`Repo` already declares `Repo::load()`"),
        "{message}"
    );
    // From a call site, and regardless of case: PHP method names are not
    // case-sensitive.
    let message = refusal(text, "find(); }", "LOAD").await;
    assert!(message.contains("`Repo::LOAD()`"), "{message}");
}

#[tokio::test]
async fn method_renamed_to_an_inherited_method() {
    let text = concat!(
        "<?php\n",
        "class Base {\n",
        "    protected function load() {}\n",
        "    private function secret() {}\n",
        "}\n",
        "trait Helps {\n",
        "    private function assist() {}\n",
        "}\n",
        "class Repo extends Base {\n",
        "    use Helps;\n",
        "    public function find() {}\n",
        "}\n",
    );
    let message = refusal(text, "find()", "load").await;
    assert!(
        message.contains("`Repo` already inherits `Base::load()`"),
        "{message}"
    );
    // A trait's private method is copied into the class.
    let message = refusal(text, "find()", "assist").await;
    assert!(
        message.contains("`Repo` already uses `Helps::assist()`"),
        "{message}"
    );
    // A parent's private method is not inherited, so the name is free.
    accepted(text, "find()", "secret").await;
}

#[tokio::test]
async fn method_renamed_to_a_subclass_method() {
    let text = concat!(
        "<?php\n",
        "class Repo {\n",
        "    public function find() {}\n",
        "}\n",
        "class CachedRepo extends Repo {\n",
        "    public function load() {}\n",
        "}\n",
    );
    let message = refusal(text, "find()", "load").await;
    assert!(
        message.contains("`CachedRepo` already declares `CachedRepo::load()`"),
        "{message}"
    );
}

#[tokio::test]
async fn method_and_property_names_do_not_collide() {
    let text = concat!(
        "<?php\n",
        "class Repo {\n",
        "    public $load;\n",
        "    public const LOAD = 1;\n",
        "    public function find() {}\n",
        "}\n",
    );
    accepted(text, "find()", "load").await;
}

#[tokio::test]
async fn property_renamed_to_a_taken_name() {
    let text = concat!(
        "<?php\n",
        "class Base {\n",
        "    protected int $total = 0;\n",
        "}\n",
        "class Cart extends Base {\n",
        "    public int $count = 0;\n",
        "    public function __construct(private string $label) {}\n",
        "    public function sum() { return $this->count + $this->label; }\n",
        "}\n",
    );
    let message = refusal(text, "$count", "total").await;
    assert!(
        message.contains("`Cart` already inherits `Base::$total`"),
        "{message}"
    );
    let message = refusal(text, "count +", "label").await;
    assert!(
        message.contains("`Cart` already declares `Cart::$label`"),
        "{message}"
    );
    // A promoted parameter declares a property too.
    let message = refusal(text, "$label", "count").await;
    assert!(
        message.contains("`Cart` already declares `Cart::$count`"),
        "{message}"
    );
}

#[tokio::test]
async fn constant_renamed_to_a_taken_name() {
    let text = concat!(
        "<?php\n",
        "enum Suit {\n",
        "    case Hearts;\n",
        "    const Wild = 'joker';\n",
        "}\n",
        "function demo() { return Suit::Wild; }\n",
    );
    let message = refusal(text, "Wild =", "Hearts").await;
    assert!(
        message.contains("`Suit` already declares `Suit::Hearts`"),
        "{message}"
    );
    // Constant names are case-sensitive.
    accepted(text, "Wild =", "HEARTS").await;
}

// ─── Functions, constants and classes ───────────────────────────────────────

#[tokio::test]
async fn function_renamed_to_a_declared_function() {
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "function slugify() {}\n",
        "function money() {}\n",
        "slugify();\n",
    );
    let message = refusal(text, "slugify()", "money").await;
    assert!(
        message.contains("`App\\money()` is already declared"),
        "{message}"
    );
    accepted(text, "slugify()", "slug").await;
}

#[tokio::test]
async fn global_function_renamed_to_a_built_in() {
    let backend = create_test_backend_with_full_stubs();
    let uri = Uri::parse("file:///conflict.php").unwrap();
    let text = concat!("<?php\n", "function measure() {}\n", "measure();\n");
    open_php(&backend, &uri, text).await;
    let message = rename_result(&backend, &uri, 2, 1, "strlen")
        .await
        .expect_err("a built-in function's name is taken");
    assert!(message.contains("`strlen()` already exists"), "{message}");
}

#[tokio::test]
async fn constant_renamed_to_a_declared_constant() {
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "const LIMIT = 1;\n",
        "const MAX = 2;\n",
        "echo LIMIT;\n",
    );
    let message = refusal(text, "LIMIT = 1", "MAX").await;
    assert!(
        message.contains("the constant `App\\MAX` is already declared"),
        "{message}"
    );
}

#[tokio::test]
async fn class_renamed_to_a_declared_class() {
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "class Order {}\n",
        "class Invoice {}\n",
        "new Order();\n",
    );
    let message = refusal(text, "Order {}", "Invoice").await;
    assert!(
        message.contains("`App\\Invoice` is already declared"),
        "{message}"
    );
}

// ─── Variables ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn variable_renamed_to_a_parameter() {
    let text = concat!(
        "<?php\n",
        "function f(string $text) {\n",
        "    $slug = trim($text);\n",
        "    return $slug;\n",
        "}\n",
        "function g() {\n",
        "    $other = 1;\n",
        "    return $other;\n",
        "}\n",
    );
    let message = refusal(text, "$slug", "text").await;
    assert!(
        message.contains("a variable `$text` is already used in this scope"),
        "{message}"
    );
    // The same name in another function is a different variable.
    accepted(text, "$other", "text").await;
    let message = refusal(text, "$other", "$_GET").await;
    assert!(message.contains("superglobal"), "{message}");
}

#[tokio::test]
async fn variable_renamed_to_a_closure_capture() {
    let text = concat!(
        "<?php\n",
        "function f(array $rows, int $limit) {\n",
        "    return array_map(function ($row) use ($limit) {\n",
        "        $value = $row * 2;\n",
        "        return min($value, $limit);\n",
        "    }, $rows);\n",
        "}\n",
    );
    let message = refusal(text, "$value", "limit").await;
    assert!(message.contains("`$limit`"), "{message}");
    // A variable of the enclosing function the closure does not capture
    // is not visible inside it.
    accepted(text, "$value", "rows").await;
}

#[tokio::test]
async fn promoted_parameter_renamed_to_another_parameter() {
    let text = concat!(
        "<?php\n",
        "class Point {\n",
        "    public function __construct(public int $x, int $y) {}\n",
        "}\n",
    );
    let message = refusal(text, "$x", "y").await;
    assert!(message.contains("`$y`"), "{message}");
}

#[tokio::test]
async fn label_of_a_promoted_parameter_renamed_to_a_taken_property() {
    let text = concat!(
        "<?php\n",
        "class Point {\n",
        "    public int $y = 0;\n",
        "    public function __construct(public int $x) {}\n",
        "}\n",
        "new Point(x: 1);\n",
    );
    let message = refusal(text, "x: 1", "y").await;
    assert!(
        message.contains("`Point` already declares `Point::$y`"),
        "{message}"
    );
}

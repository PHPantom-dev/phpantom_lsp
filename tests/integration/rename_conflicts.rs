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

/// Open `files` in one backend and rename the first occurrence of `needle`
/// in the first of them.
async fn rename_across(
    files: &[(&str, &str)],
    needle: &str,
    new_name: &str,
) -> Result<Option<WorkspaceEdit>, String> {
    let backend = create_test_backend();
    for (path, text) in files {
        open_php(&backend, &Uri::parse(path).unwrap(), text).await;
    }
    let (path, text) = files[0];
    let (line, character) = line_char_of(text, needle);
    rename_result(
        &backend,
        &Uri::parse(path).unwrap(),
        line,
        character + 1,
        new_name,
    )
    .await
}

#[tokio::test]
async fn function_renamed_to_a_name_a_caller_imports() {
    let declaration = (
        "file:///slugify.php",
        "<?php\nnamespace App;\nfunction slugify() {}\n",
    );
    let other = (
        "file:///money.php",
        "<?php\nnamespace Other;\nfunction money() {}\n",
    );
    let caller = (
        "file:///caller.php",
        concat!(
            "<?php\n",
            "namespace App;\n",
            "use function Other\\money;\n",
            "slugify();\n",
        ),
    );
    let message = rename_across(&[declaration, other, caller], "slugify", "money")
        .await
        .expect_err("the call would reach Other\\money()");
    assert!(
        message.contains("caller.php imports `Other\\money()` under that name"),
        "{message}"
    );

    // An import of the function itself would end up next to the other one.
    let importer = (
        "file:///importer.php",
        concat!(
            "<?php\n",
            "namespace Web;\n",
            "use function App\\slugify;\n",
            "use function Other\\money;\n",
        ),
    );
    let message = rename_across(&[declaration, other, importer], "slugify", "money")
        .await
        .expect_err("two imports would claim `money`");
    assert!(message.contains("importer.php imports"), "{message}");

    // A caller that reaches the function through an alias keeps the alias.
    let aliased = (
        "file:///aliased.php",
        concat!(
            "<?php\n",
            "namespace Web;\n",
            "use function App\\slugify as slug;\n",
            "use function Other\\money;\n",
            "slug();\n",
        ),
    );
    let edit = rename_across(&[declaration, other, aliased], "slugify", "money").await;
    assert!(matches!(edit, Ok(Some(_))), "{edit:?}");
}

#[tokio::test]
async fn constant_renamed_to_a_name_a_caller_imports() {
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "use const Other\\MAX;\n",
        "const LIMIT = 1;\n",
        "echo LIMIT;\n",
    );
    let message = refusal(text, "LIMIT = 1", "MAX").await;
    assert!(
        message.contains("imports the constant `Other\\MAX` under that name"),
        "{message}"
    );
    // Constant names are case-sensitive.
    accepted(text, "LIMIT = 1", "Max").await;
}

#[tokio::test]
async fn namespaced_function_renamed_over_a_global_fallback() {
    let global = ("file:///money.php", "<?php\nfunction money() {}\n");
    let declaration = (
        "file:///slugify.php",
        "<?php\nnamespace App;\nfunction slugify() {}\nslugify();\n",
    );
    let caller = ("file:///caller.php", "<?php\nnamespace App;\nmoney();\n");
    let message = rename_across(&[declaration, global, caller], "slugify", "money")
        .await
        .expect_err("`money()` in App would stop reaching the global function");
    assert!(
        message.contains("caller.php uses the global `money()` by its short name"),
        "{message}"
    );

    // A fully qualified call keeps reaching the global function.
    let qualified = ("file:///caller.php", "<?php\nnamespace App;\n\\money();\n");
    let edit = rename_across(&[declaration, global, qualified], "slugify", "money").await;
    assert!(matches!(edit, Ok(Some(_))), "{edit:?}");
}

#[tokio::test]
async fn namespaced_constant_renamed_over_a_global_fallback() {
    let global = ("file:///max.php", "<?php\nconst MAX = 2;\n");
    let declaration = (
        "file:///limit.php",
        "<?php\nnamespace App;\nconst LIMIT = 1;\necho MAX;\n",
    );
    let message = rename_across(&[declaration, global], "LIMIT", "MAX")
        .await
        .expect_err("`MAX` in App would stop reaching the global constant");
    assert!(
        message.contains("limit.php uses the global constant `MAX` by its short name"),
        "{message}"
    );
}

#[tokio::test]
async fn global_function_renamed_to_a_name_a_caller_namespace_declares() {
    let declaration = ("file:///slugify.php", "<?php\nfunction slugify() {}\n");
    let caller = (
        "file:///caller.php",
        "<?php\nnamespace App;\nfunction money() {}\nslugify();\n",
    );
    let message = rename_across(&[declaration, caller], "slugify", "money")
        .await
        .expect_err("the call would reach App\\money()");
    assert!(
        message.contains("caller.php, `money` would reach `App\\money()` instead"),
        "{message}"
    );

    let qualified = (
        "file:///caller.php",
        "<?php\nnamespace App;\nfunction money() {}\n\\slugify();\n",
    );
    let edit = rename_across(&[declaration, qualified], "slugify", "money").await;
    assert!(matches!(edit, Ok(Some(_))), "{edit:?}");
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

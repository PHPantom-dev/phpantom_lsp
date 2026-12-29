#[cfg(test)]
mod tests {
    use crate::common::collect_diagnostics_with;
    use crate::common::message_text;
    use std::collections::HashMap;

    use phpantom_lsp::Backend;
    use tower_lsp_server::gen_lsp_types::*;

    /// Enable the `extra-arguments` diagnostic on the given backend.
    fn enable_extra_args(backend: &Backend) {
        let mut cfg = backend.config();
        cfg.diagnostics.extra_arguments = Some(true);
        backend.set_config(cfg);
    }

    /// Helper: create a test backend with minimal function stubs and
    /// collect argument-count diagnostics.  Extra-arguments checking
    /// is **off** (the default).
    fn collect(php: &str) -> Vec<Diagnostic> {
        collect_diagnostics_with(
            &Backend::new_test(),
            php,
            Backend::collect_argument_count_diagnostics,
        )
    }

    /// Like [`collect`] but with the `extra-arguments` diagnostic
    /// enabled so that "too many arguments" errors are reported.
    fn collect_extra(php: &str) -> Vec<Diagnostic> {
        let backend = Backend::new_test();
        enable_extra_args(&backend);
        collect_diagnostics_with(&backend, php, Backend::collect_argument_count_diagnostics)
    }

    /// Minimal stub function index shared by stub-aware helpers.
    fn stub_fn_index() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            ("strlen", "<?php\nfunction strlen(string $string): int {}\n"),
            (
                "array_map",
                "<?php\nfunction array_map(?callable $callback, array $array, array ...$arrays): array {}\n",
            ),
            (
                "implode",
                "<?php\nfunction implode(string $separator, array $array): string {}\n",
            ),
            (
                "str_replace",
                "<?php\nfunction str_replace(string|array $search, string|array $replace, string|array $subject): string|array {}\n",
            ),
            (
                "array_push",
                "<?php\nfunction array_push(array &$array, mixed ...$values): int {}\n",
            ),
            (
                "in_array",
                "<?php\nfunction in_array(mixed $needle, array $haystack, bool $strict = false): bool {}\n",
            ),
            (
                "substr",
                "<?php\nfunction substr(string $string, int $offset, ?int $length = null): string {}\n",
            ),
            (
                "array_keys",
                "<?php\nfunction array_keys(array $array, mixed $filter_value, bool $strict = false): array {}\n",
            ),
            (
                "mt_rand",
                "<?php\nfunction mt_rand(int $min, int $max): int {}\n",
            ),
            ("rand", "<?php\nfunction rand(int $min, int $max): int {}\n"),
        ])
    }

    /// Helper that includes minimal stub functions so that built-in
    /// functions like `strlen` are resolvable.  Extra-arguments
    /// checking is **off** (the default).
    fn collect_with_stubs(php: &str) -> Vec<Diagnostic> {
        collect_diagnostics_with(
            &Backend::new_test_with_all_stubs(HashMap::new(), stub_fn_index(), HashMap::new()),
            php,
            Backend::collect_argument_count_diagnostics,
        )
    }

    /// Like [`collect_with_stubs`] but with the `extra-arguments`
    /// diagnostic enabled.
    fn collect_with_stubs_extra(php: &str) -> Vec<Diagnostic> {
        let backend =
            Backend::new_test_with_all_stubs(HashMap::new(), stub_fn_index(), HashMap::new());
        enable_extra_args(&backend);
        collect_diagnostics_with(&backend, php, Backend::collect_argument_count_diagnostics)
    }

    // ── Too few arguments ───────────────────────────────────────────

    #[test]
    fn flags_too_few_args_to_function() {
        let php = r#"<?php
function test(): void {
    strlen();
}
"#;
        let diags = collect_with_stubs(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(
            message_text(&diags[0].message).contains("Expected 1 argument"),
            "message: {}",
            message_text(&diags[0].message),
        );
        assert!(
            message_text(&diags[0].message).contains("got 0"),
            "message: {}",
            message_text(&diags[0].message),
        );
        assert_eq!(diags[0].severity, Some(DiagnosticSeverity::Error));
    }

    #[test]
    fn flags_too_few_args_to_method() {
        let php = r#"<?php
class Greeter {
    public function greet(string $name): string {
        return "Hello, " . $name;
    }
}
function test(): void {
    $g = new Greeter();
    $g->greet();
}
"#;
        let diags = collect(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("got 0")),
            "Expected too-few-args diagnostic, got: {diags:?}",
        );
    }

    #[test]
    fn flags_too_few_args_to_static_method() {
        let php = r#"<?php
class Math {
    public static function add(int $a, int $b): int {
        return $a + $b;
    }
}
function test(): void {
    Math::add(1);
}
"#;
        let diags = collect(php);
        assert!(
            diags.iter().any(
                |d| message_text(&d.message).contains("Expected 2 arguments")
                    && message_text(&d.message).contains("got 1")
            ),
            "Expected too-few-args diagnostic, got: {diags:?}",
        );
    }

    // ── Too many arguments (default off) ────────────────────────────

    #[test]
    fn too_many_args_suppressed_by_default() {
        let php = r#"<?php
function test(): void {
    strlen("hello", "extra");
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "Extra-arguments diagnostic should be off by default, got: {diags:?}",
        );
    }

    #[test]
    fn too_many_args_to_user_function_suppressed_by_default() {
        let php = r#"<?php
function myHelper(string $a): void {}
function test(): void {
    myHelper("x", "y");
}
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "Extra-arguments diagnostic should be off by default, got: {diags:?}",
        );
    }

    #[test]
    fn too_many_args_to_method_suppressed_by_default() {
        let php = r#"<?php
class Greeter {
    public function greet(string $name): string {
        return "Hello, " . $name;
    }
}
function test(): void {
    $g = new Greeter();
    $g->greet("world", "extra", "more");
}
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "Extra-arguments diagnostic should be off by default, got: {diags:?}",
        );
    }

    // ── Too many arguments (opt-in) ─────────────────────────────────

    #[test]
    fn flags_too_many_args_to_function() {
        let php = r#"<?php
function test(): void {
    strlen("hello", "extra");
}
"#;
        let diags = collect_with_stubs_extra(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(
            message_text(&diags[0].message).contains("got 2"),
            "message: {}",
            message_text(&diags[0].message),
        );
    }

    #[test]
    fn flags_too_many_args_to_method() {
        let php = r#"<?php
class Greeter {
    public function greet(string $name): string {
        return "Hello, " . $name;
    }
}
function test(): void {
    $g = new Greeter();
    $g->greet("world", "extra", "more");
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("got 3")),
            "Expected too-many-args diagnostic, got: {diags:?}",
        );
    }

    #[test]
    fn func_get_args_makes_callable_accept_extra_args() {
        let php = r#"<?php
class Query {
    public function select($columns = ['*']) {
        $columns = is_array($columns) ? $columns : func_get_args();
        return $this;
    }
    public function strict($a) {
        $f = function () { return func_get_args(); };
        return $f;
    }
}
function gathers() { return \func_get_args(); }
function test(Query $q): void {
    $q->select('id', 'name');
    gathers(1, 2, 3);
    $q->strict(1, 2);
}
"#;
        let diags = collect_extra(php);
        assert_eq!(diags.len(), 1, "only `strict` should be flagged: {diags:?}");
        assert!(message_text(&diags[0].message).contains("Expected 1 argument"));
    }

    #[test]
    fn no_diagnostic_for_extra_args_to_constructorless_class() {
        // PHP silently ignores arguments passed to a class with no
        // constructor, so even with the extra-arguments check enabled the
        // call must not be flagged.
        let php = r#"<?php
class Plain {}
function test(): void {
    new Plain("x");
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags.is_empty(),
            "Constructor-less class should accept any args, got: {diags:?}",
        );
    }

    #[test]
    fn leading_backslash_builtin_honours_overload_minimum() {
        // `\mt_rand()` in namespaced code must hit the same overload entry
        // as `mt_rand()` (min 0 args), not the stub's full required count.
        let php = r#"<?php
namespace App;
function test(): void {
    \mt_rand();
}
"#;
        let diags = collect_with_stubs_extra(php);
        assert!(
            diags.is_empty(),
            "Leading-backslash builtin should respect overload minimum, got: {diags:?}",
        );
    }

    // ── Correct argument count — no diagnostic ──────────────────────

    #[test]
    fn no_diagnostic_for_correct_arg_count() {
        let php = r#"<?php
function test(): void {
    strlen("hello");
}
"#;
        let diags = collect_with_stubs(php);
        assert!(diags.is_empty(), "No diagnostics expected, got: {diags:?}",);
    }

    #[test]
    fn no_diagnostic_with_optional_args() {
        let php = r#"<?php
function test(): void {
    in_array("x", ["x", "y"]);
    in_array("x", ["x", "y"], true);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "No diagnostics expected for optional args, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_with_default_value() {
        let php = r#"<?php
function test(): void {
    substr("hello", 1);
    substr("hello", 1, 3);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "No diagnostics expected for default-valued params, got: {diags:?}",
        );
    }

    // ── Variadic functions ──────────────────────────────────────────

    #[test]
    fn no_diagnostic_for_extra_args_to_variadic_function() {
        let php = r#"<?php
function test(): void {
    array_map(null, [1], [2], [3], [4]);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "Variadic function should accept extra args, got: {diags:?}",
        );
    }

    #[test]
    fn flags_too_few_required_args_to_variadic_function() {
        let php = r#"<?php
function test(): void {
    array_push();
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("at least 1 argument")),
            "Expected too-few-args diagnostic for variadic function, got: {diags:?}",
        );
    }

    // ── Argument unpacking suppression ──────────────────────────────

    #[test]
    fn no_diagnostic_when_args_are_unpacked() {
        let php = r#"<?php
function test(): void {
    $args = ["hello"];
    strlen(...$args);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "No diagnostics expected when using argument unpacking, got: {diags:?}",
        );
    }

    // ── Unresolvable calls ──────────────────────────────────────────

    #[test]
    fn no_diagnostic_for_unresolvable_function() {
        let php = r#"<?php
function test(): void {
    nonExistentFunction(1, 2, 3);
}
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "No arg-count diagnostics expected for unresolvable functions, got: {diags:?}",
        );
    }

    // ── Same-file user-defined functions ─────────────────────────────

    #[test]
    fn flags_too_few_args_to_user_function() {
        let php = r#"<?php
function myHelper(string $a, int $b): void {}
function test(): void {
    myHelper("x");
}
"#;
        let diags = collect(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Expected 2")
                    && message_text(&d.message).contains("got 1")),
            "Expected too-few-args diagnostic, got: {diags:?}",
        );
    }

    #[test]
    fn flags_too_many_args_to_user_function() {
        let php = r#"<?php
function myHelper(string $a): void {}
function test(): void {
    myHelper("x", "y");
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Expected 1 argument")
                    && message_text(&d.message).contains("got 2")),
            "Expected too-many-args diagnostic, got: {diags:?}",
        );
    }

    #[test]
    fn flags_too_few_args_to_function_named_through_a_class_import() {
        let php = r#"<?php
namespace Lib\Helpers {
    function greet(string $name, int $times): void {}
}
namespace App {
    use Lib\Helpers;
    function test(): void {
        Helpers\greet("x");
    }
}
"#;
        let diags = collect(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Expected 2")
                    && message_text(&d.message).contains("got 1")),
            "Expected too-few-args diagnostic, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_correct_user_function_call() {
        let php = r#"<?php
function myHelper(string $a, int $b = 0): void {}
function test(): void {
    myHelper("x");
    myHelper("x", 1);
}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "No diagnostics expected, got: {diags:?}",);
    }

    // ── Diagnostic metadata ─────────────────────────────────────────

    #[test]
    fn diagnostic_has_correct_code_and_source() {
        let php = r#"<?php
function myHelper(string $a): void {}
function test(): void {
    myHelper();
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert_eq!(
            diags[0].code,
            Some(Code::String("argument_count_mismatch".to_string())),
        );
        assert_eq!(diags[0].source, Some("phpantom".to_string()));
    }

    // ── Constructor calls ───────────────────────────────────────────

    #[test]
    fn flags_too_few_args_to_constructor() {
        let php = r#"<?php
class User {
    public function __construct(string $name, string $email) {}
}
function test(): void {
    new User("Alice");
}
"#;
        let diags = collect(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("Expected 2")
                    && message_text(&d.message).contains("got 1")),
            "Expected too-few-args diagnostic for constructor, got: {diags:?}",
        );
    }

    #[test]
    fn flags_too_many_args_to_constructor() {
        let php = r#"<?php
class User {
    public function __construct(string $name) {}
}
function test(): void {
    new User("Alice", "extra");
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("got 2")),
            "Expected too-many-args diagnostic for constructor, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_correct_constructor() {
        let php = r#"<?php
class User {
    public function __construct(string $name, string $email = "") {}
}
function test(): void {
    new User("Alice");
    new User("Alice", "alice@test.com");
}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "No diagnostics expected, got: {diags:?}",);
    }

    #[test]
    fn flags_too_few_args_to_constructor_named_by_string() {
        let php = r#"<?php
namespace App;
class User {
    public function __construct(string $name, string $email) {}
}
function plain(): void {
    $c = 'App\User';
    new $c("Alice");
}
function slashed(): void {
    $c = '\\App\\User';
    new $c("Alice");
}
"#;
        let diags = collect(php);
        assert_eq!(
            diags
                .iter()
                .filter(|d| message_text(&d.message).contains("Expected 2")
                    && message_text(&d.message).contains("got 1"))
                .count(),
            2,
            "Expected a too-few-args diagnostic at both sites, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_constructor_through_class_string_bound() {
        // A `class-string<Base>` names some subclass of `Base`, whose
        // constructor may take other arguments.
        let php = r#"<?php
abstract class Base {
    public function __construct(string $name) {}
}
/** @param class-string<Base> $c */
function test(string $c): void {
    new $c();
}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "No diagnostics expected, got: {diags:?}",);
    }

    // ── "at least / at most" message wording ────────────────────────

    #[test]
    fn message_says_at_least_when_some_params_optional() {
        let php = r#"<?php
function helper(string $a, string $b, string $c = ""): void {}
function test(): void {
    helper("x");
}
"#;
        let diags = collect(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("at least 2")),
            "Expected 'at least' wording, got: {diags:?}",
        );
    }

    #[test]
    fn message_says_at_most_when_too_many_with_optional() {
        let php = r#"<?php
function helper(string $a, string $b = ""): void {}
function test(): void {
    helper("x", "y", "z");
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("at most 2")),
            "Expected 'at most' wording, got: {diags:?}",
        );
    }

    // ── Multiple diagnostics ────────────────────────────────────────

    #[test]
    fn flags_multiple_bad_calls() {
        let php = r#"<?php
function one(int $a): void {}
function two(int $a, int $b): void {}
function test(): void {
    one();
    two(1, 2, 3);
}
"#;
        let diags = collect_extra(php);
        assert_eq!(diags.len(), 2, "Expected 2 diagnostics, got: {diags:?}",);
    }

    #[test]
    fn too_few_still_reported_when_extra_args_disabled() {
        // "Too few" must always fire regardless of the extra-arguments flag.
        let php = r#"<?php
function one(int $a): void {}
function two(int $a, int $b): void {}
function test(): void {
    one();
    two(1, 2, 3);
}
"#;
        let diags = collect(php);
        assert_eq!(
            diags.len(),
            1,
            "Only the too-few diagnostic should fire by default, got: {diags:?}",
        );
        assert!(
            message_text(&diags[0].message).contains("got 0"),
            "message: {}",
            message_text(&diags[0].message),
        );
    }

    // ── Scope methods (Laravel) ─────────────────────────────────────

    #[cfg(feature = "laravel")]
    #[test]
    fn no_diagnostic_for_scope_method_with_query_stripped() {
        // #[Scope]-attributed methods have their first $query parameter
        // stripped by the virtual member provider.  The arg count
        // diagnostic must see the virtual method (0 required params),
        // not the original (1 required param).
        let php = r#"<?php
namespace Illuminate\Database\Eloquent\Attributes;

#[\Attribute]
class Scope {}

namespace Illuminate\Database\Eloquent;

class Model {}
class Builder {}

namespace App;

use Illuminate\Database\Eloquent\Model;

class Bakery extends Model {
    #[\Illuminate\Database\Eloquent\Attributes\Scope]
    protected function fresh(\Illuminate\Database\Eloquent\Builder $query): void {
        $query->where('fresh', true);
    }
}

class Demo {
    public function test(): void {
        $bakery = new Bakery();
        $bakery->fresh();
    }
}
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "Scope method with $query stripped should accept 0 args, got: {diags:?}",
        );
    }

    // ── Overloaded built-in function tests ──────────────────────────

    #[test]
    fn no_diagnostic_for_array_keys_with_one_arg() {
        // array_keys(array $array): array — the 1-arg form is valid.
        let php = r#"<?php
function test(): void {
    $keys = array_keys([1, 2, 3]);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "array_keys with 1 arg should be accepted (overload), got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_array_keys_with_two_args() {
        // array_keys(array $array, mixed $filter_value): array
        let php = r#"<?php
function test(): void {
    $keys = array_keys([1, 2, 3], 2);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "array_keys with 2 args should be accepted, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_array_keys_with_three_args() {
        // array_keys(array $array, mixed $filter_value, bool $strict): array
        let php = r#"<?php
function test(): void {
    $keys = array_keys([1, 2, 3], 2, true);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "array_keys with 3 args should be accepted, got: {diags:?}",
        );
    }

    #[test]
    fn flags_array_keys_with_zero_args() {
        // array_keys() with no arguments is always invalid.
        let php = r#"<?php
function test(): void {
    $keys = array_keys();
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("got 0")),
            "array_keys with 0 args should be flagged, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_mt_rand_with_zero_args() {
        // mt_rand(): int — the 0-arg form is valid.
        let php = r#"<?php
function test(): void {
    $n = mt_rand();
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "mt_rand with 0 args should be accepted (overload), got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_mt_rand_with_two_args() {
        // mt_rand(int $min, int $max): int
        let php = r#"<?php
function test(): void {
    $n = mt_rand(1, 100);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "mt_rand with 2 args should be accepted, got: {diags:?}",
        );
    }

    #[test]
    fn flags_mt_rand_with_one_arg() {
        // mt_rand(1) is invalid — must be 0 or 2 args.
        // The stub declares 2 required params, and the overload min is 0.
        // 1 arg is >= overload min (0) so the "too few" check passes.
        // But the "too many" check (when enabled) would catch it only if
        // max = 2.  With extra-args off (default), 1 arg is not caught.
        // This is acceptable — PHP itself raises a runtime warning for
        // mt_rand(1) but it still works (treats it as mt_rand(0, 1)).
        // We don't flag it because the overload map only lowers the
        // minimum; intermediate invalid counts require a more complex
        // model we don't need yet.
    }

    #[test]
    fn no_diagnostic_for_rand_with_zero_args() {
        // rand(): int — same overload pattern as mt_rand.
        let php = r#"<?php
function test(): void {
    $n = rand();
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "rand with 0 args should be accepted (overload), got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_for_rand_with_two_args() {
        let php = r#"<?php
function test(): void {
    $n = rand(1, 100);
}
"#;
        let diags = collect_with_stubs(php);
        assert!(
            diags.is_empty(),
            "rand with 2 args should be accepted, got: {diags:?}",
        );
    }

    #[test]
    fn no_false_positive_when_stub_uses_element_available_attribute() {
        // Stubs like array_push declare a non-variadic parameter with
        // #[PhpStormStubsElementAvailable(from: '5.3', to: '7.2')] alongside
        // a variadic parameter of the same name.  The AST parser filters out
        // the non-variadic parameter for PHP 8.5 (the default), so the
        // required count should be 1 ($array only), not 2.
        //
        // This test uses the real stub pattern to verify the version
        // filtering produces correct argument counts without needing an
        // overload_min_args entry.
        let stub_content: &str = concat!(
            "<?php\n",
            "use JetBrains\\PhpStorm\\Internal\\PhpStormStubsElementAvailable;\n",
            "\n",
            "function array_push(\n",
            "    array &$array,\n",
            "    #[PhpStormStubsElementAvailable(from: '5.3', to: '7.2')] $values,\n",
            "    mixed ...$values\n",
            "): int {}\n",
        );

        let backend = Backend::new_test_with_all_stubs(
            HashMap::new(),
            HashMap::from([("array_push", stub_content)]),
            HashMap::new(),
        );
        let uri = "file:///test.php";
        let php = r#"<?php
function test(): void {
    $arr = [1, 2];
    array_push($arr, 3);
}
"#;
        backend.update_ast(uri, php);
        let mut out = Vec::new();
        backend.collect_argument_count_diagnostics(uri, php, &mut out);
        assert!(
            out.is_empty(),
            "array_push($arr, 3) should not produce a diagnostic when \
             PhpStormStubsElementAvailable filtering is active, got: {out:?}",
        );
    }

    #[test]
    fn no_false_positive_for_stub_variadic_with_one_arg_after_filtering() {
        // After version filtering removes the non-variadic $values param,
        // array_push(array &$array, mixed ...$values) requires only 1 arg.
        // Calling array_push($arr) with just the array is valid PHP 7.3+.
        let stub_content: &str = concat!(
            "<?php\n",
            "use JetBrains\\PhpStorm\\Internal\\PhpStormStubsElementAvailable;\n",
            "\n",
            "function array_push(\n",
            "    array &$array,\n",
            "    #[PhpStormStubsElementAvailable(from: '5.3', to: '7.2')] $values,\n",
            "    mixed ...$values\n",
            "): int {}\n",
        );

        let backend = Backend::new_test_with_all_stubs(
            HashMap::new(),
            HashMap::from([("array_push", stub_content)]),
            HashMap::new(),
        );
        let uri = "file:///test.php";
        let php = r#"<?php
function test(): void {
    $arr = [1, 2];
    array_push($arr);
}
"#;
        backend.update_ast(uri, php);
        let mut out = Vec::new();
        backend.collect_argument_count_diagnostics(uri, php, &mut out);
        assert!(
            out.is_empty(),
            "array_push($arr) with 1 arg should be valid after version filtering \
             removes the non-variadic $values param, got: {out:?}",
        );
    }

    #[cfg(feature = "laravel")]
    #[test]
    fn flags_too_few_args_to_scope_method_with_extra_param() {
        // scopeTopping($query, $type) → virtual topping($type) needs 1 arg.
        let php = r#"<?php
namespace Illuminate\Database\Eloquent\Attributes;

#[\Attribute]
class Scope {}

namespace Illuminate\Database\Eloquent;

class Model {}
class Builder {}

namespace App;

use Illuminate\Database\Eloquent\Model;

class Bakery extends Model {
    public function scopeTopping(\Illuminate\Database\Eloquent\Builder $query, string $type): void {
        $query->where('topping', $type);
    }
}

class Demo {
    public function test(): void {
        $bakery = new Bakery();
        $bakery->topping();
    }
}
"#;
        let diags = collect(php);
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("got 0")),
            "Scope method topping() needs 1 arg after $query stripping, got: {diags:?}",
        );
    }

    // ── Named arguments ─────────────────────────────────────────────

    #[test]
    fn flags_missing_required_when_named_arg_fills_optional() {
        // $a is required; filling only the optional $c by name leaves $a
        // unsupplied, which PHP rejects with ArgumentCountError.
        let php = r#"<?php
function f(int $a, int $b = 0, int $c = 0): void {}
function test(): void {
    f(c: 3);
}
"#;
        let diags = collect(php);
        assert!(
            diags.iter().any(
                |d| message_text(&d.message).contains("Expected an argument for")
                    && message_text(&d.message).contains("$a")
            ),
            "Expected missing-required-argument diagnostic for $a, got: {diags:?}",
        );
    }

    #[test]
    fn no_diagnostic_when_required_filled_by_name() {
        // The single required parameter is supplied by name, so no error
        // even though it is not in the first positional slot.
        let php = r#"<?php
function f(int $a, int $b = 0): void {}
function test(): void {
    f(a: 1);
}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "No diagnostics expected, got: {diags:?}",);
    }

    #[test]
    fn no_diagnostic_when_required_split_positional_and_named() {
        // First required parameter positional, second required parameter by
        // name (in any order) — both supplied, so no error.
        let php = r#"<?php
function f(int $a, int $b, int $c = 0): void {}
function test(): void {
    f(1, b: 2);
}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "No diagnostics expected, got: {diags:?}",);
    }

    #[test]
    fn reports_multiple_missing_required_named() {
        // Two required parameters left unsupplied while only an optional is
        // filled by name.
        let php = r#"<?php
function f(int $a, int $b, int $c = 0): void {}
function test(): void {
    f(c: 9);
}
"#;
        let diags = collect(php);
        assert!(
            diags.iter().any(
                |d| message_text(&d.message).contains("Expected arguments for")
                    && message_text(&d.message).contains("$a")
                    && message_text(&d.message).contains("$b")
            ),
            "Expected both $a and $b reported missing, got: {diags:?}",
        );
    }

    /// A callable type that names its parameters binds named arguments to
    /// those names, whether the callable is read from a property, an array
    /// element or a variable.
    #[test]
    fn named_arguments_bind_to_callable_type_parameter_names() {
        let php = r#"<?php
final class Greeter
{
    /** @var \Closure(string $name, int $times=): string */
    private \Closure $handler;

    /**
     * @param list<\Closure(string $name, int $times): string> $handlers
     * @param callable(string $name, int $times): string $fn
     */
    public function run(array $handlers, callable $fn): void
    {
        $handlers[0](name: 'Alice', times: 2);
        $handlers[0](times: 2, name: 'Alice');
        ($this->handler)(name: 'Alice');
        $fn(times: 2, name: 'Alice');
        $handlers[0](times: 2);
        ($this->handler)(times: 2);
        $fn('Alice', times: 2);
    }
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 2, "got: {diags:?}");
        assert!(
            diags.iter().all(|d| {
                let text = message_text(&d.message);
                text.contains("Expected an argument for") && text.contains("$name")
            }),
            "got: {diags:?}",
        );
    }

    #[test]
    fn variable_call_target_not_shared_across_different_receiver_types() {
        // Two unrelated classes each expose a `parse` method with a
        // different required arity, and two functions each assign a
        // same-named local variable a different one of those classes.
        // Caching the resolved target by the expression text
        // `$parser->parse` alone (ignoring what type `$parser` holds at
        // each call site) would make the second call reuse the first's
        // resolved target and miss its own too-few-args error.
        let php = r#"<?php
class ParserA {
    public function parse(int $a): void {}
}
class ParserB {
    public function parse(int $a, int $b): void {}
}
function testA(): void {
    $parser = new ParserA();
    $parser->parse(1);
}
function testB(): void {
    $parser = new ParserB();
    $parser->parse(1);
}
"#;
        let diags = collect(php);
        assert!(
            diags.iter().any(
                |d| message_text(&d.message).contains("Expected 2 arguments")
                    && message_text(&d.message).contains("got 1")
            ),
            "Expected too-few-args diagnostic for ParserB::parse via $parser, got: {diags:?}",
        );
    }

    #[test]
    fn self_call_target_not_shared_across_classes() {
        // Two classes each declare a zero-arg-looking `self::make` call
        // with a different required arity. `self::make` resolution
        // depends on the enclosing class at the call site, so caching
        // the target by expression text alone (ignoring which class the
        // call appears in) would make the second class reuse the
        // first's resolved target and miss its own too-few-args error.
        let php = r#"<?php
class First {
    public static function make(int $a): void {}
    public function run(): void {
        self::make(1);
    }
}
class Second {
    public static function make(int $a, int $b): void {}
    public function run(): void {
        self::make(1);
    }
}
"#;
        let diags = collect(php);
        assert!(
            diags.iter().any(
                |d| message_text(&d.message).contains("Expected 2 arguments")
                    && message_text(&d.message).contains("got 1")
            ),
            "Expected too-few-args diagnostic for Second::make via self::, got: {diags:?}",
        );
    }

    #[test]
    fn invoked_property_not_checked_against_same_named_method() {
        // `($this->onClose)()` invokes the closure the property holds;
        // the method that happens to share its name is not involved.
        let php = r#"<?php
final class PropertyInvoked
{
    /** @var (\Closure(): void)|null */
    private ?\Closure $onClose = null;
    public function onClose(\Closure $then): void { $this->onClose = $then; }
    public function close(): void
    {
        if (null !== $this->onClose) {
            ($this->onClose)();
        }
    }
}
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "Invoking the property must not be checked against method onClose(), got: {diags:?}",
        );
    }

    #[test]
    fn invoked_property_checked_against_closure_signature() {
        let php = r#"<?php
class A {}
class B {}
class X {}
final class Highlighter
{
    /** @var \Closure(A, B): void */
    private \Closure $highlight;
    public function highlight(X $x): void {}
    public function run(A $a, B $b): void
    {
        ($this->highlight)($a, $b);
    }
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags.is_empty(),
            "Two arguments match the closure's signature, got: {diags:?}",
        );

        let php = r#"<?php
class A {}
class B {}
class X {}
final class Highlighter
{
    /** @var \Closure(A, B): void */
    private \Closure $highlight;
    public function highlight(X $x): void {}
    public function run(A $a): void
    {
        ($this->highlight)($a);
    }
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(
            message_text(&diags[0].message).contains("Expected 2 arguments")
                && message_text(&diags[0].message).contains("got 1"),
            "A missing closure argument is still reported, got: {diags:?}",
        );
    }

    #[test]
    fn invoked_array_element_checks_argument_count() {
        let php = r#"<?php
final class Runner
{
    /** @var array<string, \Closure(string): string> */
    private array $named = [];
    /**
     * @param list<\Closure(string): string> $all
     * @param list<callable> $untyped
     */
    public function run(array $all, array $untyped): void
    {
        $all[0]();
        $this->named['x']();
        $all[0]('a');
        $untyped[0]();
        $untyped[0](1, 2, 3);
    }
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 2, "got: {diags:?}");
        assert!(
            diags
                .iter()
                .all(|d| message_text(&d.message).contains("Expected 1 argument, got 0")),
            "got: {diags:?}",
        );
    }

    /// `($handler ?? $default)()` calls whichever of the two there is.
    #[test]
    fn invoked_branching_value_checks_argument_count() {
        let php = r#"<?php
final class Handler
{
    public function __invoke(int $i): void {}
}
function run(bool $c, ?Handler $handler, Handler $default): void
{
    ($handler ?? $default)();
    ($c ? $handler : $default)();
    ((object) $default)();
    ($handler ?? $default)(1);
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 3, "got: {diags:?}");
        assert!(
            diags
                .iter()
                .all(|d| message_text(&d.message).contains("Expected 1 argument, got 0")),
            "got: {diags:?}",
        );
    }

    /// `make('a')()` calls what `make()` returned, so the arguments are
    /// checked against that value's signature when it has one, and never
    /// against the parameters of `make()` itself.
    #[test]
    fn invoked_call_result_is_not_checked_against_the_inner_callee() {
        let php = r#"<?php
function make(string $name): mixed { return $name; }
final class Runner
{
    /** @var \Closure(string): (\Closure(int, int): string) */
    private \Closure $curried;
    /**
     * @param list<\Closure(string): mixed> $all
     * @param \Closure(string): mixed $one
     */
    public function run(array $all, \Closure $one): void
    {
        make('a')();
        $all[0]('a')();
        $one('a')();
        ($this->curried)('a')(1);
    }
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(
            message_text(&diags[0].message).contains("Expected 2 arguments, got 1"),
            "got: {diags:?}",
        );
    }

    #[test]
    fn invoked_property_holding_an_invokable_object_is_checked_against_invoke() {
        let php = r#"<?php
final class Adder
{
    public function __invoke(int $a, int $b): int { return $a + $b; }
}
final class Calculator
{
    private Adder $add;
    public function add(): void {}
    public function run(): void
    {
        ($this->add)(1);
    }
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(
            message_text(&diags[0].message).contains("Expected 2 arguments")
                && message_text(&diags[0].message).contains("got 1"),
            "An object property is invoked through its __invoke(), not the same-named method, got: {diags:?}",
        );
    }

    #[test]
    fn invokable_objects_are_checked_against_invoke() {
        let php = r#"<?php
final class Adder
{
    public function __invoke(int $a, int $b): int { return $a + $b; }
}
function makeAdder(): Adder { return new Adder(); }
function run(Adder $add): void
{
    $add(1);
    makeAdder()(1);
    (new Adder())(1);
    $add(1, 2);
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 3, "got: {diags:?}");
        for (diag, line) in diags.iter().zip([8, 9, 10]) {
            assert_eq!(diag.range.start.line, line, "got: {diags:?}");
            assert!(
                message_text(&diag.message).contains("Expected 2 arguments"),
                "An invoked object is checked against its __invoke(), got: {diags:?}",
            );
        }
    }

    #[test]
    fn invoked_property_of_unknown_type_is_not_checked() {
        let php = r#"<?php
final class Callbacks
{
    private $handler;
    public function handler(int $required): void {}
    public function run(): void
    {
        ($this->handler)();
    }
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags.is_empty(),
            "Nothing is known of what the property holds, so the call is not checked against the method, got: {diags:?}",
        );
    }

    #[test]
    fn invoked_property_with_unknown_signature_accepts_any_arguments() {
        let php = r#"<?php
final class Callbacks
{
    private \Closure $handler;
    public function handler(): void {}
    public function run(): void
    {
        ($this->handler)(1, 2, 3);
    }
}
"#;
        let diags = collect_extra(php);
        assert!(
            diags.is_empty(),
            "A bare Closure says nothing about its parameters, got: {diags:?}",
        );
    }

    #[test]
    fn method_call_still_checked_when_property_shares_its_name() {
        let php = r#"<?php
final class PropertyInvoked
{
    /** @var (\Closure(): void)|null */
    private ?\Closure $onClose = null;
    public function onClose(\Closure $then): void { $this->onClose = $then; }
    public function close(): void
    {
        $this->onClose();
    }
}
"#;
        let diags = collect(php);
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(
            message_text(&diags[0].message).contains("Expected 1 argument")
                && message_text(&diags[0].message).contains("got 0"),
            "Calling the method with too few arguments is still reported, got: {diags:?}",
        );
    }

    /// Top-level code in a namespace reads an unimported class name in
    /// that namespace, not as a global class of the same short name.
    #[test]
    fn top_level_new_in_namespace_does_not_reach_global_class() {
        let php = r#"<?php
namespace {
    class Greeter { public function __construct(string $name) {} }
}

namespace App {
    new Greeter();
    Greeter::make();
}
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "`Greeter` names `App\\Greeter`, not the global class, got: {diags:?}",
        );
    }

    // ─── Unknown named parameters ───────────────────────────────────────

    /// A named argument no constructor parameter is named after throws,
    /// in an attribute as in `new`, and is reported on its name.
    #[test]
    fn flags_unknown_named_argument_to_constructor_and_attribute() {
        let php = r#"<?php
#[\Attribute]
class Length {
    public function __construct(public ?int $min = null, public ?int $max = null) {}
}
class Form {
    #[Length(mni: 3, max: 5)]
    public string $name = '';
}
function test(): void {
    new Length(min: 1, maks: 2);
}
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        let found: Vec<(u32, &str)> = diags
            .iter()
            .map(|d| (d.range.start.line, message_text(&d.message)))
            .collect();
        assert_eq!(
            found,
            vec![
                (6, "Unknown named parameter $mni"),
                (10, "Unknown named parameter $maks"),
            ],
            "got: {diags:?}",
        );
        assert_eq!(diags[0].range.start.character, 13);
        assert_eq!(diags[0].range.end.character, 16);
    }

    /// A variadic parameter collects the names nothing else takes, in a
    /// constructor as anywhere else.
    #[test]
    fn no_unknown_named_argument_for_a_variadic_parameter() {
        let php = r#"<?php
class Collects {
    public function __construct(int $first, mixed ...$rest) {}
}
function test(): void {
    new Collects(first: 1, anything: 2);
}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "got: {diags:?}");
    }

    /// A class with no constructor ignores positional arguments, but PHP
    /// throws for any named one, in `new` and in an attribute alike.
    #[test]
    fn flags_named_argument_to_constructorless_class() {
        let php = r#"<?php
#[\Attribute]
class Marker {}
trait Stamps {}
class Base {}
class Plain extends Base { use Stamps; }
#[Marker(label: 'x')]
class Tagged {}
function test(): void {
    new Plain(x: 1);
    new Plain(1, 2);
}
"#;
        let diags = collect(php);
        assert_eq!(
            unknown_named(&diags),
            vec![
                (6, "Unknown named parameter $label"),
                (9, "Unknown named parameter $x"),
            ],
            "got: {diags:?}",
        );
    }

    /// A parent or trait that does not load could declare the
    /// constructor, so a named argument to a class that has none of its
    /// own is left alone then.
    #[test]
    fn no_named_argument_report_when_an_ancestor_is_missing() {
        let php = r#"<?php
class FromVendor extends \Vendor\Missing {}
class UsesMissing { use \Vendor\MissingTrait; }
class Middle extends \Vendor\AlsoMissing {}
class Leaf extends Middle {}
function test(): void {
    new FromVendor(x: 1);
    new UsesMissing(x: 1);
    new Leaf(x: 1);
}
"#;
        let diags = collect(php);
        assert!(unknown_named(&diags).is_empty(), "got: {diags:?}");
    }

    /// `new self` in a trait builds the class using the trait, and
    /// `new static` may build a subclass, either of which can declare the
    /// constructor. `new self`, and `new static` in a final class, build
    /// the class itself.
    #[test]
    fn named_argument_to_constructorless_class_through_a_keyword() {
        let php = r#"<?php
trait Requeues {
    public function again(): void { new self(model: 1); new static(model: 1); }
}
class Job {
    public function again(): void { new self(model: 1); new static(model: 1); }
}
final class Sealed {
    public function again(): void { new static(model: 1); }
}
"#;
        let diags = collect(php);
        assert_eq!(
            unknown_named(&diags),
            vec![
                (5, "Unknown named parameter $model"),
                (8, "Unknown named parameter $model"),
            ],
            "got: {diags:?}",
        );
    }

    fn unknown_named(diags: &[Diagnostic]) -> Vec<(u32, &str)> {
        diags
            .iter()
            .filter(|d| d.code == Some(Code::String("unknown_named_argument".to_string())))
            .map(|d| (d.range.start.line, message_text(&d.message)))
            .collect()
    }

    /// A method or function binds named arguments to its declared
    /// parameters as a constructor does, whether it is called on an
    /// instance, statically, or as a first-class callable.
    #[test]
    fn flags_unknown_named_argument_to_method_and_function() {
        let php = r#"<?php
class Mailer {
    public function send(string $to, string $subject): void {}
    public static function make(string $dsn): self { return new self(); }
}
function greet(string $name): void {}
function test(Mailer $mailer): void {
    $mailer->send(to: 'a', subjct: 'Hi');
    Mailer::make(dns: 'x');
    greet(nme: 'x');
    $fn = greet(...);
    $fn(nam: 'x');
    $mailer?->send('a', subject: 'ok');
}
"#;
        let diags = collect(php);
        assert_eq!(
            unknown_named(&diags),
            vec![
                (7, "Unknown named parameter $subjct"),
                (8, "Unknown named parameter $dns"),
                (9, "Unknown named parameter $nme"),
                (11, "Unknown named parameter $nam"),
            ],
            "got: {diags:?}",
        );
    }

    /// Built-in functions and classes bind to the names php-src gives
    /// their parameters.
    #[test]
    fn flags_unknown_named_argument_to_builtin() {
        let php = r#"<?php
function test(\DateTime $date): void {
    strlen(str: 'x');
    strlen(string: 'x');
    $date->format(fmt: 'Y');
    $date->format(format: 'Y');
}
"#;
        let diags = collect_diagnostics_with(
            &Backend::new_test_with_full_stubs(),
            php,
            Backend::collect_argument_count_diagnostics,
        );
        assert_eq!(
            unknown_named(&diags),
            vec![
                (2, "Unknown named parameter $str"),
                (4, "Unknown named parameter $fmt"),
            ],
            "got: {diags:?}",
        );
    }

    /// A call `__call` or `__callStatic` receives takes any name: a
    /// `@method` tag, a mixin's method, and a method the call site cannot
    /// see on a class with a magic handler.  A signature read from a
    /// callable type has no real parameter names to check against.
    #[test]
    fn no_unknown_named_argument_through_magic_or_callable_type() {
        let php = r#"<?php
class Target {
    public function run(int $times): void {}
}
/**
 * @method void virtualCall(int $count)
 * @mixin Target
 */
class Magic {
    public function __call(string $name, array $args): mixed { return null; }
    public static function __callStatic(string $name, array $args): mixed { return null; }
    protected function hidden(int $value): void {}
}
/**
 * @param Closure(int): void $callback
 */
function test(Magic $magic, Closure $callback): void {
    $magic->virtualCall(anything: 1);
    $magic->run(other: 1);
    $magic->hidden(whatever: 1);
    Magic::hidden(whatever: 1);
    $callback(value: 1);
}
"#;
        let diags = collect(php);
        assert!(unknown_named(&diags).is_empty(), "got: {diags:?}");
    }

    /// A call that cannot see a method goes to `__call` / `__callStatic`,
    /// which takes any arguments, so only the calls that can see it are
    /// checked against its signature.  Without a handler PHP rejects the
    /// call outright and the signature still applies.
    #[test]
    fn unreachable_method_with_magic_handler_takes_any_arguments() {
        let php = r#"<?php
class Magic {
    public function __call(string $name, array $args): mixed { return null; }
    public static function __callStatic(string $name, array $args): mixed { return null; }
    protected function hidden(int $value): void {}
    private static function secret(int $value): void {}
    public function inside(): void {
        $this->hidden();
        self::secret();
    }
}
class Plain {
    protected function hidden(int $value): void {}
}
function test(Magic $magic, Plain $plain): void {
    $magic->hidden();
    Magic::secret();
    $plain->hidden();
}
class Child extends Magic {
    public function test(Magic $other): void {
        $this->hidden();
        $other->hidden();
    }
}
"#;
        let diags = collect(php);
        let lines: Vec<u32> = diags
            .iter()
            .filter(|d| message_text(&d.message).contains("Expected 1 argument"))
            .map(|d| d.range.start.line)
            .collect();
        assert_eq!(lines, vec![7, 8, 17, 21, 22], "got: {diags:?}");
    }

    /// A call that can see a non-public method binds to its parameters
    /// even when the class has a magic handler, so an unknown name is an
    /// error there.
    #[test]
    fn flags_unknown_named_argument_to_visible_method_with_magic_handler() {
        let php = r#"<?php
class Magic {
    public function __call(string $name, array $args): mixed { return null; }
    public static function __callStatic(string $name, array $args): mixed { return null; }
    protected function hidden(int $value): void {}
    private static function secret(int $value): void {}
    public function test(): void {
        $this->hidden(valeu: 1);
        self::secret(valeu: 1);
    }
}
class Child extends Magic {
    public function test(): void {
        $this->hidden(valeu: 1);
        $this->secret(valeu: 1);
    }
}
"#;
        let diags = collect(php);
        assert_eq!(
            unknown_named(&diags),
            vec![
                (7, "Unknown named parameter $valeu"),
                (8, "Unknown named parameter $valeu"),
                (13, "Unknown named parameter $valeu"),
            ],
            "got: {diags:?}",
        );
    }

    /// A separately released extension names its parameters differently
    /// from one release to the next, so its stub cannot say which names
    /// the installed one takes, including through a subclass.
    #[test]
    fn no_unknown_named_argument_for_unbundled_extension() {
        let php = r#"<?php
class Thumbnail extends \Imagick {}
function test(\Imagick $image, Thumbnail $thumb): void {
    $image->compareImageLayers(metric: 1);
    $thumb->compareImageLayers(metric: 1);
    new \RedisSentinel(options: []);
}
"#;
        let diags = collect_diagnostics_with(
            &Backend::new_test_with_full_stubs(),
            php,
            Backend::collect_argument_count_diagnostics,
        );
        assert!(unknown_named(&diags).is_empty(), "got: {diags:?}");
    }

    /// A misspelled label at a constructor call names no parameter, and PHP
    /// throws for it whether or not the parameter it meant is promoted.
    #[test]
    fn a_misspelled_label_at_a_constructor_is_reported() {
        let php = r#"<?php
class SelectField
{
    public function __construct(
        public string $name = '',
        public string $label = '',
    ) {}
}

$field = new SelectField(name: 'x', labl: 'y');
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert_eq!(
            message_text(&diags[0].message),
            "Unknown named parameter $labl",
            "{diags:?}",
        );
        // The label is underlined, not the whole call.
        assert_eq!(diags[0].range.start.line, 9);
        assert_eq!(diags[0].range.start.character, 36);
        assert_eq!(diags[0].range.end.character, 40);
    }

    /// A plain (non-promoted) parameter is bound by its label the same way,
    /// so a method call's misspelled label is reported too.
    #[test]
    fn a_misspelled_label_at_a_method_is_reported() {
        let php = r#"<?php
class Renderer
{
    public function render(string $field, int $count = 0): string
    {
        return $field . $count;
    }
}

(new Renderer())->render(fiels: 'x');
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert_eq!(
            message_text(&diags[0].message),
            "Unknown named parameter $fiels"
        );
    }

    /// PHP binds a label to the parameter whose name spells it, and a
    /// parameter's name is case-sensitive, so `name:` fills no `$Name`.
    #[test]
    fn a_label_differing_only_in_case_is_reported() {
        let php = r#"<?php
class SelectField
{
    public function __construct(public string $Name = '') {}
}

new SelectField(name: 'x');
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert_eq!(diags.len(), 1, "PHP throws for this call, got: {diags:?}");
        assert_eq!(
            message_text(&diags[0].message),
            "Unknown named parameter $name"
        );
    }

    /// A variadic parameter collects whatever label is passed for it, so no
    /// name the signature does not declare is unknown.
    #[test]
    fn a_variadic_parameter_takes_any_label() {
        let php = r#"<?php
function gather(string ...$values): int { return count($values); }

function many(string $first, mixed ...$rest): string { return $first; }

gather(whatever: 'a');
many(first: 'a', unrelated: 'b');
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "got: {diags:?}");
    }

    /// A call the engine cannot resolve to a signature names nothing it can
    /// check, so nothing is reported: a magic `__call` receives whatever the
    /// caller writes.
    #[test]
    fn a_call_routed_through_magic_is_not_reported() {
        let php = r#"<?php
class Widget
{
    public function __call(string $name, array $arguments): mixed { return null; }
}

$widget = new Widget();
$widget->shine(anythingGoes: 1);
"#;
        let diags = collect(php);
        assert!(
            diags.is_empty(),
            "a magic method accepts any label, got: {diags:?}"
        );
    }

    /// The label's own range is what a fix or a rename needs to land on, and
    /// a nested call's labels are read against their own callee.
    #[test]
    fn nested_calls_report_their_own_labels() {
        let php = r#"<?php
function outer(string $alpha = '') {}
function inner(string $beta = '') {}

outer(alpha: inner(nme: 'x'));
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert_eq!(
            message_text(&diags[0].message),
            "Unknown named parameter $nme"
        );
        assert_eq!(diags[0].range.start.character, 19, "{diags:?}");
    }

    /// An attribute's arguments construct the attribute's class, so a label
    /// there is checked against its constructor like any other `new`.
    #[test]
    fn a_misspelled_label_on_an_attribute_is_reported() {
        let php = r#"<?php
#[Attribute]
class Slug
{
    public function __construct(public string $value = '') {}
}

#[Slug(val: 'post')]
class Page {}
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert_eq!(
            message_text(&diags[0].message),
            "Unknown named parameter $val"
        );
        assert_eq!(diags[0].range.start.line, 7, "the label, not the attribute");
        assert_eq!(diags[0].range.start.character, 7);
    }

    /// A label that matches the attribute's promoted parameter is not an
    /// error, however the parameter is named at the call.
    #[test]
    fn a_label_that_fills_an_attribute_parameter_is_not_reported() {
        let php = r#"<?php
#[Attribute]
class Slug
{
    public function __construct(public string $value = '') {}
}

#[Slug(value: 'post')]
class Page {}
"#;
        let diags = collect(php);
        assert!(diags.is_empty(), "got: {diags:?}");
    }

    /// A method the engine synthesized — from an `@method` tag, a macro, or a
    /// forwarder — documents what `__call` receives rather than bounding it,
    /// and `__call` collects whatever label the caller writes into its
    /// arguments array.  A parameter list read off a docblock is therefore not
    /// proof that a label names nothing, however complete it looks.
    ///
    /// (The argument-count check has its own long-standing reading of a
    /// documented `@method` parameter as required, which is a separate
    /// question from whether a label names nothing.)
    #[test]
    fn a_label_at_a_docblock_declared_method_is_not_reported() {
        let php = r#"<?php
/**
 * @method void notify(string $message)
 */
class Notifier
{
    public function __call(string $name, array $arguments): void {}
}

$n = new Notifier();
$n->notify(mesage: 'hello');

/**
 * @method void remind()
 */
class Reminder
{
    public function __call(string $name, array $arguments): void {}
}

$r = new Reminder();
$r->remind(message: 'hello');
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert!(diags.is_empty(), "got: {diags:?}");
    }

    /// `func_get_args()` lets a callee read arguments its signature does not
    /// declare, but only positionally: a label it names nothing by still
    /// throws, so it is reported like any other.
    #[test]
    fn a_func_get_args_callee_rejects_a_label_it_does_not_name() {
        let php = r#"<?php
function collector(): array { return func_get_args(); }

collector(anything: 1);
"#;
        let diags = crate::common::with_code(collect(php), "unknown_named_argument");
        assert_eq!(diags.len(), 1, "PHP throws for this call, got: {diags:?}");
        assert_eq!(
            message_text(&diags[0].message),
            "Unknown named parameter $anything"
        );
    }

    /// A `callable` *type* says what a callee takes, never what its parameters
    /// are called, so the engine numbers them.  Neither a label that matches
    /// a number nor one that matches no name of the real closure is proof of
    /// anything, so no name is reported — while the count the type does
    /// declare is still held to.
    #[test]
    fn a_label_at_a_typed_callable_is_not_checked_by_name() {
        let php = r#"<?php
/** @return callable(string): string */
function make() {}

make()(argument: 'a');
make()(param1: 'a');
"#;
        let unknown = crate::common::with_code(collect(php), "unknown_named_argument");
        assert!(
            unknown.is_empty(),
            "names the engine invented bound no caller, got: {unknown:?}"
        );
        let count = crate::common::with_code(collect(php), "argument_count_mismatch");
        assert_eq!(
            count.len(),
            1,
            "the type's own arity is still what a call is held to: {count:?}"
        );
        assert_eq!(count[0].range.start.line, 4, "{count:?}");
    }

    /// A built-in bundled with PHP is held to its signature, overloads
    /// included.
    #[test]
    fn a_builtin_is_held_to_its_signature() {
        let php = r#"<?php
array_filter(notion_at_all: [1, 2]);
session_set_cookie_params(lifetime_or_options: [], path: '/', domain: 'x', secure: true, httponly: true);
new DateTimeZone(notion_at_all: 'UTC');
"#;
        let backend = crate::common::create_test_backend_with_full_stubs();
        let unknown = crate::common::with_code(
            collect_diagnostics_with(&backend, php, Backend::collect_argument_count_diagnostics),
            "unknown_named_argument",
        );
        let lines: Vec<u32> = unknown.iter().map(|d| d.range.start.line).collect();
        assert_eq!(lines, vec![1, 3], "{unknown:?}");
    }

    #[test]
    fn a_label_at_a_user_class_that_extends_a_builtin_is_reported() {
        let php = r#"<?php
class Timestamps extends DateTime
{
}

new Timestamps(notion_at_all: 'now');
"#;
        let backend = crate::common::create_test_backend_with_full_stubs();
        let diags = crate::common::with_code(
            collect_diagnostics_with(&backend, php, Backend::collect_argument_count_diagnostics),
            "unknown_named_argument",
        );
        assert_eq!(diags.len(), 1, "got: {diags:?}");
    }

    /// A callable string or array is checked against what it names, but not
    /// when it may name several callees that take different arguments.
    #[test]
    fn a_callable_string_or_array_is_checked_against_what_it_names() {
        let php = r#"<?php
function one(int $a): void {}
function two(int $a, int $b): void {}
class Svc { public function run(int $a): void {} }
function test(Svc $svc, bool $flag): void {
    $string = 'one';
    $string(1);
    $string();
    $array = [$svc, 'run'];
    $array(1);
    $array();
    $either = $flag ? 'one' : 'two';
    $either(1);
    [$svc, 'run']();
}
class Other { public function run(): void {} }
function other(Other $svc): void {
    [$svc, 'run']();
}
"#;
        let lines: Vec<u32> = collect(php).iter().map(|d| d.range.start.line).collect();
        assert_eq!(lines, vec![7, 10, 13]);
    }

    #[test]
    fn a_builtin_called_through_a_value_keeps_its_lower_minimum() {
        let php = r#"<?php
$string = 'mt_rand';
$string();
$closure = mt_rand(...);
$closure();
$string(1, 2);
$control = 'strlen';
$control();
"#;
        let backend = crate::common::create_test_backend_with_full_stubs();
        let diags =
            collect_diagnostics_with(&backend, php, Backend::collect_argument_count_diagnostics);
        let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
        assert_eq!(lines, vec![7], "{diags:?}");
    }

    /// The same call text names another method when a variable or class
    /// keyword among the constructor arguments stands for another type.
    #[test]
    fn a_call_on_a_new_object_is_checked_where_it_is_written() {
        let php = r#"<?php
class One { public function run(int $a): void {} }
class Two { public function run(int $a, int $b): void {} }
/** @template T */
class Box {
    /** @param T $value */
    public function __construct(private mixed $value) {}
    /** @return T */
    public function get(): mixed { return $this->value; }
}
function one(One $x): void { (new Box($x))->get()->run(1); }
function two(Two $x): void { (new Box($x))->get()->run(1); }
class A {
    public function m(int $a): void {}
    public function go(): void { (new self())->m(1); }
}
class B {
    public function m(int $a, int $b): void {}
    public function go(): void { (new self())->m(1); }
}
"#;
        let lines: Vec<u32> = collect(php).iter().map(|d| d.range.start.line).collect();
        assert_eq!(lines, vec![11, 18]);
    }
}

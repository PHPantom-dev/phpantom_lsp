#[cfg(test)]
mod tests {
    use crate::common::collect_diagnostics_with;
    use crate::common::message_text;
    use phpantom_lsp::Backend;
    use phpantom_lsp::types::PhpVersion;
    use tower_lsp_server::gen_lsp_types::*;

    /// Helper: create a test backend, open a file, and collect
    /// unused-variable diagnostics.
    fn collect(php: &str) -> Vec<Diagnostic> {
        collect_diagnostics_with(
            &Backend::new_test(),
            php,
            Backend::collect_unused_variable_diagnostics,
        )
    }

    /// Helper: same as `collect` but with a specific PHP version.
    fn collect_with_version(php: &str, version: PhpVersion) -> Vec<Diagnostic> {
        let backend = Backend::new_test();
        backend.set_php_version(version);
        collect_diagnostics_with(&backend, php, Backend::collect_unused_variable_diagnostics)
    }

    // ═══════════════════════════════════════════════════════════════
    // PHP version gating for catch variables
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn skips_catch_variable_on_php7() {
        // Before PHP 8.0, catch variables are mandatory syntax —
        // there is no way to omit them, so flagging is pure noise.
        let diags = collect_with_version(
            r#"<?php
function foo() {
    try {
        doSomething();
    } catch (Exception $e) {
    }
}
"#,
            PhpVersion::new(7, 4),
        );
        assert!(
            diags.is_empty(),
            "catch variable should not be flagged on PHP 7.x: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn flags_catch_variable_on_php8() {
        let diags = collect_with_version(
            r#"<?php
function foo() {
    try {
        doSomething();
    } catch (Exception $e) {
    }
}
"#,
            PhpVersion::new(8, 0),
        );
        assert_eq!(diags.len(), 1);
        assert!(message_text(&diags[0].message).contains("$e"));
    }

    // ═══════════════════════════════════════════════════════════════
    // Basic cases
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn flags_unused_variable_in_function() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = 1;
}
"#,
        );
        assert_eq!(diags.len(), 1);
        assert!(message_text(&diags[0].message).contains("$x"));
        assert!(message_text(&diags[0].message).contains("Unused variable"));
    }

    #[test]
    fn no_diagnostic_when_variable_is_read() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = 1;
    echo $x;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn no_diagnostic_when_variable_is_used_in_dynamic_property_access() {
        let diags = collect(
            r#"<?php
function foo(object $message, string $type) {
    $attribute = strtolower($type);
    return $message->{$attribute};
}
"#,
        );
        assert!(
            diags.is_empty(),
            "dynamic property selector should count as a read"
        );
    }

    #[test]
    fn no_diagnostic_when_variable_is_used_as_dynamic_method_name() {
        let diags = collect(
            r#"<?php
function foo(object $response, string $value, bool $cond) {
    $assertion = $cond ? 'assertSee' : 'assertDontSee';
    $response->{$assertion}($value);
}
"#,
        );
        assert!(
            diags.is_empty(),
            "braced dynamic method-name selector should count as a read, got: {diags:?}"
        );
    }

    #[test]
    fn no_diagnostic_when_variable_is_used_as_nullsafe_dynamic_method_name() {
        let diags = collect(
            r#"<?php
function foo(?object $response, string $value, string $method) {
    $response?->{$method}($value);
}
"#,
        );
        assert!(
            diags.is_empty(),
            "null-safe dynamic method-name selector should count as a read, got: {diags:?}"
        );
    }

    #[test]
    fn no_diagnostic_when_variable_is_used_as_static_dynamic_method_name() {
        let diags = collect(
            r#"<?php
function foo(string $value, string $method) {
    Cls::{$method}($value);
}
"#,
        );
        assert!(
            diags.is_empty(),
            "static dynamic method-name selector should count as a read, got: {diags:?}"
        );
    }

    #[test]
    fn no_diagnostic_when_variable_is_used_in_first_class_callable_method_name() {
        let diags = collect(
            r#"<?php
class Greeter {
    public function callable(): \Closure {
        $method = 'hello';
        return $this->$method(...);
    }
    public function braced(): \Closure {
        $name = 'hello';
        return $this->{$name}(...);
    }
    public static function staticCallable(): \Closure {
        $method = 'world';
        return static::$method(...);
    }
}
"#,
        );
        assert!(
            diags.is_empty(),
            "dynamic method name in a first-class callable should count as a read, got: {diags:?}"
        );
    }

    #[test]
    fn skips_unused_parameter() {
        // Parameters are intentionally not flagged until suppression
        // support is available — callbacks, interface implementations,
        // and framework conventions often require specific signatures.
        let diags = collect(
            r#"<?php
function foo($x) {
    return 1;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn no_diagnostic_for_used_parameter() {
        let diags = collect(
            r#"<?php
function foo($x) {
    return $x;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn no_diagnostic_for_underscore_prefix() {
        let diags = collect(
            r#"<?php
function foo($_unused) {
    $_ = 1;
    $_skip = 2;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn no_diagnostic_for_this() {
        let diags = collect(
            r#"<?php
class Foo {
    public function bar() {
        $x = $this->value;
        echo $x;
    }
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn flags_unused_in_method() {
        let diags = collect(
            r#"<?php
class Foo {
    public function bar() {
        $unused = 42;
    }
}
"#,
        );
        assert_eq!(diags.len(), 1);
        assert!(message_text(&diags[0].message).contains("$unused"));
    }

    #[test]
    fn no_diagnostic_for_global_scope() {
        let diags = collect(
            r#"<?php
$x = 1;
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn no_diagnostic_for_variable_read_in_arrow_function() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = 1;
    $fn = fn() => $x;
    echo $fn;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn no_diagnostic_for_variable_captured_by_closure() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = 1;
    $fn = function() use ($x) {
        echo $x;
    };
    echo $fn;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn flags_unused_foreach_binding() {
        let diags = collect(
            r#"<?php
function foo($items) {
    foreach ($items as $key => $value) {
        echo $value;
    }
}
"#,
        );
        // $key is unused
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("$key"))
        );
    }

    #[test]
    fn no_diagnostic_for_byref_out_param() {
        let diags = collect(
            r#"<?php
function test(string $domain): bool {
    $dummy = [];
    return getmxrr($domain, $dummy);
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$dummy")),
            "Got unexpected diagnostic for $dummy: {:?}",
            diags
        );
    }

    #[test]
    fn no_diagnostic_for_foreach_by_reference_binding() {
        let diags = collect(
            r#"<?php
function test() {
    $values = [1, 2, 3];
    foreach ($values as &$value) {
        $value = 4;
    }
    var_dump($values);
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$value")),
            "Got unexpected diagnostic for $value: {:?}",
            diags
        );
    }

    #[test]
    fn no_diagnostic_for_underscore_foreach_key() {
        let diags = collect(
            r#"<?php
function foo($items) {
    foreach ($items as $_ => $value) {
        echo $value;
    }
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn diagnostic_has_correct_code_and_tags() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = 1;
}
"#,
        );
        assert_eq!(diags.len(), 1);
        assert_eq!(
            diags[0].code,
            Some(Code::String("unused_variable".to_string()))
        );
        assert_eq!(diags[0].severity, Some(DiagnosticSeverity::Hint));
        assert_eq!(diags[0].tags, Some(vec![DiagnosticTag::Unnecessary]));
        assert_eq!(diags[0].source, Some("phpantom".to_string()));
    }

    #[test]
    fn no_diagnostic_for_compound_assignment_read() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = 0;
    $x += 1;
    echo $x;
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn flags_multiple_unused_variables() {
        let diags = collect(
            r#"<?php
function foo() {
    $a = 1;
    $b = 2;
    $c = 3;
    echo $c;
}
"#,
        );
        assert_eq!(diags.len(), 2);
        let msgs: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
        assert!(msgs.iter().any(|m| m.contains("$a")));
        assert!(msgs.iter().any(|m| m.contains("$b")));
    }

    #[test]
    fn no_diagnostic_for_superglobals() {
        let diags = collect(
            r#"<?php
function foo() {
    $x = $_GET['id'];
    echo $x;
}
"#,
        );
        assert!(diags.is_empty());
    }

    // ═══════════════════════════════════════════════════════════════
    // Catch variables
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn flags_unused_catch_variable() {
        let diags = collect(
            r#"<?php
function foo() {
    try {
        something();
    } catch (\Exception $e) {
        log("error");
    }
}
"#,
        );
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("$e"))
        );
    }

    #[test]
    fn no_diagnostic_for_used_catch_variable() {
        let diags = collect(
            r#"<?php
function foo() {
    try {
        something();
    } catch (\Exception $e) {
        log($e->getMessage());
    }
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$e"))
        );
    }

    /// A caught exception stays in its variable after the catch block, and a
    /// retry loop reads it on the next pass, before the `try`.
    #[test]
    fn no_diagnostic_for_catch_variable_read_after_the_block() {
        for body in [
            "try { something(); } catch (\\Exception $e) {} return $e ?? null;",
            "try { something(); } catch (\\Exception $e) {} finally { report($e ?? null); }",
            "try { something(); } catch (\\Exception $e) {} return fn () => $e;",
            "try { something(); } catch (\\Exception $e) {} return function () use ($e) { return $e; };",
            "while (true) { if (isset($e)) { report($e); } try { return something(); } catch (\\Exception $e) {} }",
            // Read by the block the `try` is in, which binds the same name.
            "try { something(); } catch (\\TypeError $e) { try { something(); } catch (\\Exception $e) {} report($e); }",
            "try { something(); } catch (\\Exception $e) {} return compact('e');",
            "try { something(); } catch (\\Exception $e) {} include 'error.php';",
            // Written through a reference, for whoever holds the other end.
            "global $e; try { something(); } catch (\\Exception $e) {}",
            "$e = null; $run = function () use (&$e) { try { something(); } catch (\\Exception $e) {} }; $run(); return $e;",
        ] {
            let diags = collect(&format!("<?php\nfunction foo() {{ {body} }}\n"));
            assert!(diags.is_empty(), "{body}: {diags:?}");
        }
    }

    /// A read the caught exception cannot reach does not use it.
    #[test]
    fn flags_catch_variable_when_only_another_binding_is_read() {
        for body in [
            "try { something(); } catch (\\TypeError $e) {} catch (\\Exception $e) { report($e); }",
            "try { something(); } catch (\\Exception $e) {} return fn ($e) => $e;",
            "try { something(); } catch (\\Exception $e) {} return function ($e) { return $e; };",
            "$e = something(); report($e); try { something(); } catch (\\Exception $e) {}",
            "include 'setup.php'; $run = function () { try { something(); } catch (\\Exception $e) {} }; $run();",
        ] {
            let diags = collect(&format!("<?php\nfunction foo() {{ {body} }}\n"));
            assert_eq!(diags.len(), 1, "{body}: {diags:?}");
            assert!(message_text(&diags[0].message).contains("$e"));
        }
    }

    #[test]
    fn no_duplicate_diagnostic_for_catch_variable() {
        let diags = collect(
            r#"<?php
function foo() {
    try {
        something();
    } catch (\Exception $e) {
        log("error");
    }
}
"#,
        );
        let e_diags: Vec<_> = diags
            .iter()
            .filter(|d| message_text(&d.message).contains("$e"))
            .collect();
        assert_eq!(
            e_diags.len(),
            1,
            "should have exactly one diagnostic for $e, got: {:?}",
            e_diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ═══════════════════════════════════════════════════════════════
    // Constructor promotion
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn no_diagnostic_for_promoted_constructor_parameter() {
        let diags = collect(
            r#"<?php
class Address {
    public function __construct(
        public readonly string $street,
        public readonly string $city,
        public readonly string $country_code,
    ) {}
}
"#,
        );
        assert!(
            diags.is_empty(),
            "promoted constructor parameters should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_promoted_mixed_visibility() {
        let diags = collect(
            r#"<?php
class Foo {
    public function __construct(
        private string $name,
        protected int $age,
        public bool $active = true,
    ) {}
}
"#,
        );
        assert!(
            diags.is_empty(),
            "promoted parameters with any visibility should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn skips_non_promoted_constructor_parameter() {
        // Unused (non-promoted) constructor parameters are intentionally
        // not flagged: reporting unused parameters is only useful once
        // users have a way to suppress the warning on parameters they
        // must keep for interface or signature compatibility.
        let diags = collect(
            r#"<?php
class Foo {
    public function __construct(string $name) {}
}
"#,
        );
        assert!(diags.is_empty());
    }

    #[test]
    fn mixed_promoted_and_non_promoted() {
        // Non-promoted parameter $unused is still a parameter, so it
        // should not be flagged until suppression support exists.
        let diags = collect(
            r#"<?php
class Foo {
    public function __construct(
        private string $name,
        string $unused,
    ) {}
}
"#,
        );
        assert!(diags.is_empty());
    }

    // ═══════════════════════════════════════════════════════════════
    // Closure callback parameters
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn no_diagnostic_for_closure_callback_parameter_used() {
        let diags = collect(
            r#"<?php
function foo() {
    $result = array_map(function ($item) {
        return $item * 2;
    }, [1, 2, 3]);
    echo $result;
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$item")),
            "closure param used in body should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_closure_callback_parameter_method_call() {
        let diags = collect(
            r#"<?php
function foo($query) {
    $query->where(function ($q) {
        $q->where('active', true);
    });
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$q")),
            "closure param used for method call should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_join_clause_callback() {
        let diags = collect(
            r#"<?php
class Repo {
    public function getItems() {
        return $this->model
            ->leftJoin('other', function ($join) {
                $join->on('a.id', '=', 'b.a_id')
                    ->where('b.active', true);
            })
            ->get();
    }
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$join")),
            "join closure param should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn skips_unused_closure_parameter() {
        // Closure parameters are skipped for the same reason as
        // regular parameters — no suppression support yet.
        let diags = collect(
            r#"<?php
function foo() {
    $result = array_map(function ($item) {
        return 42;
    }, [1, 2, 3]);
    echo $result;
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$item")),
            "closure params should not be flagged without suppression support: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_false_positive_for_closure_param_in_outer_scope() {
        // The parent function should NOT flag $q as its own unused var.
        let diags = collect(
            r#"<?php
function foo($query) {
    $query->where(function ($q) {
        $q->where('active', true);
    });
}
"#,
        );
        // $q should not appear in any diagnostic
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$q")),
            "closure param should not leak to outer scope: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_by_reference_capture_written_in_closure() {
        // A variable captured by reference and written inside the
        // closure is not unused: the write propagates to the outer
        // scope through the reference.
        let diags = collect(
            r#"<?php
function foo() {
    $lastId = null;
    $fn = function () use (&$lastId): void { $lastId = 5; };
    $fn();
    return $lastId;
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$lastId")),
            "by-reference capture should not be flagged unused: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_by_reference_capture_only_written() {
        // Even when the outer variable is never read after the closure,
        // the by-reference capture counts as a use (conservatively).
        let diags = collect(
            r#"<?php
function foo(array $items) {
    $total = 0;
    array_walk($items, function ($item) use (&$total): void {
        $total += $item;
    });
    echo $total;
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$total")),
            "by-reference capture accumulator should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn still_flags_by_value_capture_reassigned_but_unread() {
        // A by-value capture reassigned inside the closure but never
        // read there is a genuine dead write — the reassignment does
        // not escape the closure, so it should still be flagged.
        let diags = collect(
            r#"<?php
function foo() {
    $x = 1;
    $fn = function () use ($x): void { $x = 5; };
    $fn();
}
"#,
        );
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("$x")),
            "dead by-value capture write should still be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_global_only_written() {
        // `global $x` binds `$x` to the global variable, so writing it
        // updates global state even when this function never reads it.
        let diags = collect(
            r#"<?php
function setup() {
    global $config, $html, $pagination;
    $config = ['name' => 'blog'];
    $html['title'] = 'x';
    $pagination['size'] = 10;
}
"#,
        );
        assert!(
            diags.is_empty(),
            "writes to globals should not be flagged unused: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_global_in_closure() {
        let diags = collect(
            r#"<?php
function setup() {
    $fn = function (): void {
        global $counter;
        $counter = 5;
    };
    $fn();
}
"#,
        );
        assert!(
            diags.is_empty(),
            "a global written inside a closure should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_diagnostic_for_write_through_reference_assignment() {
        let diags = collect(
            r#"<?php
function setFirst(array &$items) {
    $first = &$items[0];
    $first = 5;
}
"#,
        );
        assert!(
            diags.is_empty(),
            "a write through a reference should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ═══════════════════════════════════════════════════════════════
    // List destructuring
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn no_diagnostic_for_list_destructured_used_variable() {
        let diags = collect(
            r#"<?php
function foo() {
    [$fileId, $filePath] = upload();
    echo $filePath;
}
"#,
        );
        assert!(
            !diags
                .iter()
                .any(|d| message_text(&d.message).contains("$filePath")),
            "used list-destructured variable should not be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn flags_unused_list_destructured_variable() {
        let diags = collect(
            r#"<?php
function foo() {
    [$fileId, $filePath] = upload();
    echo $filePath;
}
"#,
        );
        assert!(
            diags
                .iter()
                .any(|d| message_text(&d.message).contains("$fileId")),
            "unused list-destructured variable should be flagged: {:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    // ═══════════════════════════════════════════════════════════════
    // Arrow function parameters
    // ═══════════════════════════════════════════════════════════════

    #[test]
    fn no_false_positive_for_arrow_fn_param_in_outer_scope() {
        let diags = collect(
            r#"<?php
function foo() {
    $fn = fn($x) => $x * 2;
    echo $fn;
}
"#,
        );
        // Only $fn should not be flagged; $x is used inside the arrow fn.
        // $x should not appear as an outer-scope unused variable.
        let x_diags: Vec<_> = diags
            .iter()
            .filter(|d| message_text(&d.message).contains("$x"))
            .collect();
        assert!(
            x_diags.is_empty(),
            "arrow fn param should not leak to outer scope: {:?}",
            x_diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
    }

    #[test]
    fn no_duplicate_for_nested_catch_same_variable_name() {
        // Two catch blocks using the same variable name should each
        // produce at most one diagnostic, not three.
        let diags = collect(
            r#"<?php
function foo() {
    try {
        try {
            doSomething();
        } catch (DuplicateOrder $exception) {
        }
    } catch (Throwable $exception) {
    }
    return true;
}
"#,
        );
        let exception_diags: Vec<_> = diags
            .iter()
            .filter(|d| message_text(&d.message).contains("$exception"))
            .collect();
        assert_eq!(
            exception_diags.len(),
            2,
            "expected exactly 2 diagnostics for $exception (one per catch), got {}: {:?}",
            exception_diags.len(),
            exception_diags
                .iter()
                .map(|d| &d.message)
                .collect::<Vec<_>>()
        );
        // Each diagnostic should be on a different line.
        assert_ne!(
            exception_diags[0].range.start.line, exception_diags[1].range.start.line,
            "diagnostics should be on different lines"
        );
    }

    #[test]
    fn compact_suppresses_unused_variable() {
        let diags = collect(
            r#"<?php
function foo() {
    $breadcrumb = 'home';
    $unused = 'x';
    return view('page', compact('breadcrumb'));
}
"#,
        );
        assert_eq!(diags.len(), 1);
        assert!(message_text(&diags[0].message).contains("$unused"));
    }

    #[test]
    fn fully_qualified_compact_suppresses_unused_variable() {
        let diags = collect(
            r#"<?php
namespace App;
function foo() {
    $breadcrumb = 'home';
    return view('page', \compact('breadcrumb'));
}
"#,
        );
        assert!(diags.is_empty(), "got: {diags:?}");
    }

    #[test]
    fn compact_with_array_argument_suppresses_unused_variables() {
        let diags = collect(
            r#"<?php
function foo() {
    $activeEvents = 'a';
    $showDefault = true;
    $unused = 'x';
    return compact([
        'activeEvents',
        'showDefault',
    ]);
}
"#,
        );
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(message_text(&diags[0].message).contains("$unused"));
    }

    #[test]
    fn compact_with_nested_array_argument_suppresses_unused_variables() {
        let diags = collect(
            r#"<?php
function foo() {
    $a = 1;
    $b = 2;
    $c = 3;
    return compact('a', ['b', ['c']]);
}
"#,
        );
        assert_eq!(diags.len(), 0, "got: {diags:?}");
    }

    #[test]
    fn compact_in_method_suppresses_unused_variable() {
        let diags = collect(
            r#"<?php
class Ctrl {
    public function show() {
        $brand = 'x';
        $series = 'y';
        return view('page', compact('brand', 'series'));
    }
}
"#,
        );
        assert_eq!(diags.len(), 0);
    }

    #[test]
    fn get_defined_vars_suppresses_all_unused_in_function() {
        let diags = collect(
            r#"<?php
function foo() {
    $a = 1;
    $b = 2;
    $c = 3;
    return get_defined_vars();
}
"#,
        );
        assert_eq!(diags.len(), 0);
    }

    #[test]
    fn get_defined_vars_suppresses_all_unused_in_method() {
        let diags = collect(
            r#"<?php
class Ctrl {
    public function show() {
        $x = 1;
        $y = 2;
        var_dump(get_defined_vars());
    }
}
"#,
        );
        assert_eq!(diags.len(), 0);
    }

    #[test]
    fn get_defined_vars_does_not_suppress_nested_closure_unused_variables() {
        let diags = collect(
            r#"<?php
function foo() {
    $outer = 1;
    get_defined_vars();

    $fn = function () {
        $inner = 2;
    };

    echo $fn;
}
"#,
        );
        assert_eq!(diags.len(), 1);
        assert!(message_text(&diags[0].message).contains("$inner"));
    }

    #[test]
    fn get_defined_vars_inside_array_expression_suppresses_outer_unused_variables() {
        let diags = collect(
            r#"<?php
function foo() {
    $a = 1;
    $b = 2;
    return ['vars' => get_defined_vars()];
}
"#,
        );
        assert_eq!(diags.len(), 0);
    }
    #[test]
    fn require_in_closure_suppresses_unused_use_capture() {
        // The required file's code runs in the closure's own scope, so it
        // can read `$container` by name even though the body never does.
        let diags = collect(
            r#"<?php
class Ctrl {
    public function boot(string $file, $container) {
        (static function (string $file) use ($container): void {
            require_once $file;
        })($file);
    }
}
"#,
        );
        assert_eq!(diags.len(), 0, "got: {diags:?}");
    }

    #[test]
    fn require_suppresses_unused_variables_in_the_same_function() {
        let diags = collect(
            r#"<?php
function boot(string $file) {
    $config = ['a' => 1];
    include $file;
}
"#,
        );
        assert_eq!(diags.len(), 0, "got: {diags:?}");
    }

    #[test]
    fn require_in_nested_closure_does_not_suppress_outer_unused_variables() {
        let diags = collect(
            r#"<?php
function boot(string $file) {
    $outer = 1;
    $fn = function () use ($file) {
        require $file;
    };
    $fn();
}
"#,
        );
        assert_eq!(diags.len(), 1, "got: {diags:?}");
        assert!(message_text(&diags[0].message).contains("$outer"));
    }

    // ═══════════════════════════════════════════════════════════════
    // Values replaced before anything reads them
    // ═══════════════════════════════════════════════════════════════

    /// The reported variables, each with the line of `body` it is on.
    fn unused_in(params: &str, body: &str) -> Vec<(u32, String)> {
        let mut found: Vec<_> = collect(&format!("<?php\nfunction f({params}) {{\n{body}\n}}\n"))
            .iter()
            .map(|d| (d.range.start.line - 1, message_text(&d.message).to_string()))
            .collect();
        found.sort();
        found
    }

    fn never_used(line: u32, name: &str) -> (u32, String) {
        (line, format!("Value assigned to {name} is never used"))
    }

    #[track_caller]
    fn assert_all_read(params: &str, body: &str) {
        assert_eq!(unused_in(params, body), vec![], "in:\n{body}");
    }

    #[test]
    fn flags_value_replaced_before_it_is_read() {
        assert_eq!(
            unused_in("", "$a = 1;\n$a = 2;\necho $a;"),
            vec![never_used(1, "$a")]
        );
    }

    #[test]
    fn flags_caught_exception_replaced_before_it_is_read() {
        assert_eq!(
            unused_in(
                "",
                "try {\nrun();\n} catch (Exception $e) {\n}\n$e = 'done';\necho $e;"
            ),
            vec![(3, "Unused variable $e".to_string())]
        );
    }

    #[test]
    fn flags_value_every_branch_replaces() {
        assert_eq!(
            unused_in(
                "$c",
                "$a = 0;\nif ($c) {\n$a = 1;\n} else {\n$a = 2;\n}\necho $a;"
            ),
            vec![never_used(1, "$a")]
        );
        assert_eq!(
            unused_in(
                "$c",
                "$a = 0;\nswitch ($c) {\ncase 1: $a = 1; break;\ndefault: $a = 2;\n}\necho $a;"
            ),
            vec![never_used(1, "$a")]
        );
    }

    #[test]
    fn flags_value_assigned_after_the_last_read() {
        assert_eq!(
            unused_in("", "$a = 1;\necho $a;\n$a = 2;"),
            vec![never_used(3, "$a")]
        );
    }

    #[test]
    fn flags_foreach_value_only_another_loop_reads() {
        assert_eq!(
            unused_in(
                "$rows",
                "foreach ($rows as $k => $v) {\necho $k;\n}\nforeach ($rows as $v) {\necho $v;\n}"
            ),
            vec![never_used(1, "$v")]
        );
    }

    #[test]
    fn flags_replaced_value_inside_a_closure() {
        assert_eq!(
            unused_in(
                "",
                "$a = 1;\necho $a;\nreturn function () {\n$a = 1;\n$a = 2;\nreturn $a;\n};"
            ),
            vec![never_used(4, "$a")]
        );
    }

    #[test]
    fn no_diagnostic_when_one_path_keeps_the_value() {
        assert_all_read("$c", "$a = 1;\nif ($c) {\n$a = 2;\n}\necho $a;");
        assert_all_read("$c", "$a = 1;\n$c && ($a = 2);\necho $a;");
        assert_all_read("$c", "$a = 1;\n$c ? $a = 2 : null;\necho $a;");
        assert_all_read("$c", "$a = 1;\n$c?->run($a = 2)->go();\necho $a;");
        assert_all_read("$c", "$a = 1;\nswitch ($c) {\ncase 1: $a = 2;\n}\necho $a;");
        assert_all_read(
            "$c",
            "$a = 1;\necho match ($c) { 1 => $a = 2, default => 3 };\necho $a;",
        );
    }

    #[test]
    fn no_diagnostic_when_a_loop_may_not_replace_the_value() {
        assert_all_read(
            "$rows",
            "$a = 1;\nforeach ($rows as $row) {\n$a = $row;\n}\necho $a;",
        );
        assert_all_read("", "$a = 1;\nwhile (more()) {\n$a = 2;\n}\necho $a;");
        assert_all_read(
            "",
            "$a = 1;\nfor ($i = 0; $i < 3; $i++) {\n$a = 2;\n}\necho $a;",
        );
    }

    #[test]
    fn no_diagnostic_when_the_next_pass_reads_the_value() {
        assert_all_read(
            "$rows",
            "$last = null;\nforeach ($rows as $row) {\necho $last;\n$last = $row;\n}",
        );
        assert_all_read(
            "",
            "$a = 0;\ndo {\necho $a;\n$a = next_one();\n} while (more());",
        );
        assert_all_read(
            "",
            "for ($a = 0; $a < 9; $a = $b) {\n$b = $a + 1;\nif (more()) {\ncontinue;\n}\n$b = 9;\n}",
        );
    }

    #[test]
    fn no_diagnostic_when_a_throw_keeps_the_value() {
        assert_all_read(
            "",
            "$a = 1;\ntry {\n$a = load();\n} catch (Exception) {\n}\necho $a;",
        );
        assert_all_read(
            "",
            "$ok = false;\ntry {\nrun();\n$ok = true;\n} finally {\nlog_it($ok);\n}",
        );
        assert_all_read(
            "",
            "try {\n$step = 'a';\nrun();\n$step = 'b';\nrun();\n} catch (Exception) {\necho $step;\n}",
        );
        assert_all_read(
            "",
            "$a = 1;\ntry {\ntry {\n$a = load();\n} catch (LogicException) {\n}\n} catch (Exception) {\necho $a;\n}",
        );
    }

    #[test]
    fn no_diagnostic_when_a_jump_runs_the_finally_block() {
        assert_all_read(
            "",
            "$a = 1;\ntry {\n$a = 2;\nreturn;\n} finally {\necho $a;\n}",
        );
        assert_all_read(
            "",
            "$a = 0;\nwhile (more()) {\ntry {\n$a = 1;\nbreak;\n} finally {\nrun();\n}\n$a = 2;\n}\necho $a;",
        );
    }

    #[test]
    fn follows_break_levels_and_goto() {
        assert_all_read(
            "",
            "$a = 0;\nwhile (more()) {\nwhile (more()) {\n$a = 1;\nbreak 2;\n}\n$a = 2;\n}\necho $a;",
        );
        assert_all_read("", "$a = 1;\ngoto end;\n$a = 2;\nend:\necho $a;");
    }

    #[test]
    fn no_diagnostic_when_the_new_value_is_built_from_the_old() {
        assert_all_read("", "$a = 1;\n$a = $a + 1;\necho $a;");
        assert_all_read("", "$a = [1];\n[$a, $b] = [$a, 2];\necho $a, $b;");
        assert_all_read(
            "$k",
            "$k = 'x';\n['x' => $a, $k => $b] = row();\n$k = 1;\necho $a, $b, $k;",
        );
    }

    #[test]
    fn no_diagnostic_when_a_closure_captured_the_value() {
        assert_all_read("", "$a = 1;\n$f = fn() => $a;\n$a = 2;\necho $f(), $a;");
        assert_all_read(
            "",
            "$a = 1;\n$f = function () use ($a) {\nreturn $a;\n};\n$a = 2;\necho $f(), $a;",
        );
        assert_all_read(
            "",
            "$a = 1;\n$f = function () use (&$a) {\nreturn $a;\n};\n$a = 2;\n$f();",
        );
    }

    #[test]
    fn arrow_function_parameter_is_not_the_outer_variable() {
        assert_eq!(
            unused_in("", "$a = 1;\n$f = fn($a) => $a;\n$a = 2;\necho $f(3), $a;"),
            vec![never_used(1, "$a")]
        );
    }

    #[test]
    fn no_diagnostic_when_the_value_is_shared() {
        assert_all_read("", "$a = 1;\n$b = &$a;\n$a = 2;\necho $b;");
        assert_all_read("$row", "[&$a] = $row;\necho $a;\n$a = 2;\nreturn $row;");
        assert_all_read("", "static $n = 0;\necho $n;\n$n = 5;");
        assert_all_read("&$out", "echo $out;\n$out = 5;");
    }

    #[test]
    fn no_diagnostic_when_a_callee_may_hold_a_reference() {
        let class = "class Stmt {\npublic function bind(&$v) {}\npublic function take($v) {}\n}\n";
        let body = |method: &str| {
            format!(
                "<?php\n{class}function f(Stmt $s) {{\n$n = 'a';\n$s->{method}($n);\n$n = 'b';\n$s->run();\n}}\n"
            )
        };
        assert!(collect(&body("bind")).is_empty());
        assert!(collect(&body("unknown")).is_empty());
        assert_eq!(collect(&body("take")).len(), 1);
    }

    #[test]
    fn a_method_reading_its_own_class_resolves_the_callee() {
        let php = |by_ref: &str| {
            format!(
                "<?php\nclass A {{\nprivate static function g({by_ref}$v) {{}}\nfunction f() {{\n$n = 1;\nself::g($n);\n$n = 2;\n}}\n}}\n"
            )
        };
        assert!(collect(&php("&")).is_empty());
        assert_eq!(collect(&php("")).len(), 1);
    }

    #[test]
    fn no_diagnostic_when_something_may_read_any_variable() {
        assert_all_read("", "$a = 1;\necho $$name;\n$a = 2;\necho $a;");
        assert_all_read("", "$a = 1;\neval('echo $a;');\n$a = 2;\necho $a;");
        assert_all_read("", "$a = 1;\n$f = trim($a, ?);\n$a = 2;\necho $f(''), $a;");
    }

    #[test]
    fn an_argument_bound_in_a_partial_application_is_read() {
        assert_all_read("", "$a = 'a';\nreturn str_replace($a, ?, 'abc');");
        assert_all_read("", "$a = 'a';\nreturn str_replace(subject: $a, ...);");
        assert_all_read("$o", "$a = 'a';\nreturn $o->run($a, ?);");
        assert_all_read("$f", "$a = 'a';\nreturn $f($a, ?);");
        assert!(
            collect(
                "<?php\nclass A {\nfunction f() {\n$x = 1;\n$y = 2;\nreturn [$this->a($x, ?), static::b($y, ?)];\n}\n}\n"
            )
            .is_empty()
        );
    }

    #[test]
    fn a_partial_application_reads_only_what_it_binds() {
        assert_eq!(
            unused_in(
                "",
                "$a = 1;\n$b = 1;\n$f = trim($b, ?);\n$a = 2;\necho $f(''), $a;"
            ),
            vec![never_used(1, "$a")]
        );
    }

    #[test]
    fn a_reference_bound_in_a_partial_application_stays_shared() {
        assert_all_read(
            "",
            "$f = preg_match('/a/', ?, $m);\n$m = ['x'];\n$f('a');\n$m = [];\n$f('b');",
        );
    }

    #[test]
    fn no_diagnostic_for_releasing_a_value() {
        assert_all_read("", "$lock = lock();\n$lock->run();\n$lock = null;\nrest();");
        assert_all_read("", "$a = [1];\necho $a[0];\nunset($a);");
        // Nothing is held yet, so this `null` is only a value.
        assert_eq!(
            unused_in("", "$a = null;\n$a = 2;\necho $a;"),
            vec![never_used(1, "$a")]
        );
    }

    #[test]
    fn no_diagnostic_for_replaced_parameter() {
        assert_all_read("$a", "$a = 1;\necho $a;");
    }

    #[test]
    fn destructuring_key_is_a_read() {
        assert_all_read("$row", "$k = 'id';\n[$k => $id] = $row;\necho $id;");
    }
}

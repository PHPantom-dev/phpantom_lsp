//! Integration tests for the "Inline variable" code action
//! (`refactor.inline`).
//!
//! These tests exercise the full two-phase pipeline: parsing PHP source
//! and running the safety checks (single assignment, pure RHS, no later
//! writes) to decide whether the action is offered at all, then
//! resolving the deferred action into the `WorkspaceEdit` that deletes
//! the assignment and substitutes the RHS at every read.

use crate::common::{
    apply_edits, create_test_backend, create_test_backend_with_full_stubs, extract_edits,
    find_action, get_code_actions_at, position_of, resolve_action,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

// ─── Helpers ────────────────────────────────────────────────────────────────

/// Run the inline variable action with the cursor at the start of
/// `cursor_at` in `content`, and return the resulting edits (if offered).
fn run_inline(content: &str, cursor_at: &str) -> Option<Vec<TextEdit>> {
    run_inline_with(&create_test_backend(), content, cursor_at)
}

/// [`run_inline`] against `backend`.
fn run_inline_with(backend: &Backend, content: &str, cursor_at: &str) -> Option<Vec<TextEdit>> {
    let uri = "file:///test.php";
    backend.update_ast(uri, content);

    let position = position_of(content, cursor_at);
    let actions = get_code_actions_at(backend, uri, content, position.line, position.character);
    let action = find_action(&actions, "Inline variable")?;

    // Phase 1 should have data but no edit.
    assert!(action.edit.is_none(), "Phase 1 should not compute edits");
    assert!(action.data.is_some(), "Phase 1 should attach resolve data");

    // Phase 2: resolve the action to get the workspace edit.
    let resolved = resolve_action(backend, uri, content, action);
    Some(extract_edits(&resolved))
}

// ── Basic inline ────────────────────────────────────────────────

#[test]
fn inline_simple_variable() {
    let content = r#"<?php
function foo() {
    $name = $user->getName();
    echo $name;
}
"#;
    let edits = run_inline(content, "$name = $user->getName()").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(!result.contains("$name = "), "assignment should be removed");
    assert!(
        result.contains("echo $user->getName();"),
        "read should be replaced with RHS: got:\n{}",
        result
    );
}

#[test]
fn inline_variable_multiple_reads() {
    let content = r#"<?php
function foo($user) {
    $name = $user->email;
    echo $name;
    return $name;
}
"#;
    let edits = run_inline(content, "$name = $user->email").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(!result.contains("$name = "), "assignment should be removed");
    assert!(
        result.contains("echo $user->email;"),
        "first read should be replaced: got:\n{}",
        result
    );
    assert!(
        result.contains("return $user->email;"),
        "second read should be replaced: got:\n{}",
        result
    );
}

// ── Safety: reject multiple writes ──────────────────────────────

#[test]
fn reject_multiple_writes() {
    let content = r#"<?php
function foo() {
    $name = 'hello';
    $name = 'world';
    echo $name;
}
"#;
    assert!(
        run_inline(content, "$name = 'hello'").is_none(),
        "should reject: variable is reassigned"
    );
}

// ── Safety: reject side-effectful RHS with multiple reads ───────

#[test]
fn reject_side_effects_multiple_reads() {
    let content = r#"<?php
function foo() {
    $val = getResult();
    echo $val;
    return $val;
}
"#;
    assert!(
        run_inline(content, "$val = getResult()").is_none(),
        "should reject: side-effectful RHS with multiple reads"
    );
}

#[test]
fn allow_side_effects_single_read() {
    let content = r#"<?php
function foo() {
    $val = getResult();
    echo $val;
}
"#;
    assert!(
        run_inline(content, "$val = getResult()").is_some(),
        "should allow: side-effectful RHS with single read"
    );
}

// ── Parenthesisation ────────────────────────────────────────────

#[test]
fn adds_parens_for_binary_expression() {
    let content = r#"<?php
function foo($a, $b) {
    $sum = $a + $b;
    echo $sum;
}
"#;
    let edits = run_inline(content, "$sum = $a + $b").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("echo ($a + $b);"),
        "binary expression should be wrapped in parens: got:\n{}",
        result
    );
}

#[test]
fn no_parens_for_simple_expression() {
    let content = r#"<?php
function foo($user) {
    $name = $user->name;
    echo $name;
}
"#;
    let edits = run_inline(content, "$name = $user->name").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("echo $user->name;"),
        "property access should NOT be wrapped in parens: got:\n{}",
        result
    );
}

// ── Compound assignment → reject ────────────────────────────────

#[test]
fn reject_compound_assignment() {
    // The cursor is on a compound assignment (`.=`), which is not a
    // simple `$var = expr` assignment — should not be offered.
    let content = r#"<?php
function foo() {
    $name = 'hello';
    $name .= ' world';
    echo $name;
}
"#;
    assert!(
        run_inline(content, "$name .= ' world'").is_none(),
        "should reject: compound assignment is not a simple assignment"
    );
}

// ── Method body ─────────────────────────────────────────────────

#[test]
fn inline_in_method_body() {
    let content = r#"<?php
class Foo {
    public function bar() {
        $x = 42;
        return $x;
    }
}
"#;
    let edits = run_inline(content, "$x = 42").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("return 42;"),
        "read should be replaced: got:\n{}",
        result
    );
    assert!(
        !result.contains("$x = 42"),
        "assignment should be deleted: got:\n{}",
        result
    );
}

// ── Ternary expression needs parens ─────────────────────────────

#[test]
fn adds_parens_for_ternary() {
    let content = r#"<?php
function foo($a) {
    $val = $a ? 'yes' : 'no';
    echo $val;
}
"#;
    let edits = run_inline(content, "$val = $a ? 'yes' : 'no'").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("echo ($a ? 'yes' : 'no');"),
        "ternary should be wrapped in parens: got:\n{}",
        result
    );
}

// ── Code action kind ────────────────────────────────────────────

#[test]
fn code_action_kind_is_refactor_inline() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let content = r#"<?php
function foo() {
    $x = 1;
    echo $x;
}
"#;
    backend.update_ast(uri, content);

    let position = position_of(content, "$x = 1;");
    let actions = get_code_actions_at(&backend, uri, content, position.line, position.character);
    let action = find_action(&actions, "Inline variable").expect("action should be offered");

    assert_eq!(action.kind, Some(CodeActionKind::RefactorInline));
    // Phase 1: no edit, has data.
    assert!(action.edit.is_none(), "Phase 1 should not compute edits");
    assert!(action.data.is_some(), "Phase 1 should attach resolve data");
}

// ── Title format ────────────────────────────────────────────────

#[test]
fn title_includes_variable_name() {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    let content = r#"<?php
function foo() {
    $myVar = 1;
    echo $myVar;
}
"#;
    backend.update_ast(uri, content);

    let position = position_of(content, "$myVar = 1");
    let actions = get_code_actions_at(&backend, uri, content, position.line, position.character);
    let action = find_action(&actions, "Inline variable").expect("action should be offered");

    assert_eq!(action.title, "Inline variable $myVar");
}

// ── No reads → no action ────────────────────────────────────────

#[test]
fn reject_no_reads() {
    let content = r#"<?php
function foo() {
    $x = 1;
}
"#;
    assert!(
        run_inline(content, "$x = 1;").is_none(),
        "should reject: variable has no reads"
    );
}

// ── ReadWrite (e.g. $x++) → reject ──────────────────────────────

#[test]
fn reject_read_write_usage() {
    let content = r#"<?php
function foo() {
    $x = 0;
    $x++;
}
"#;
    assert!(
        run_inline(content, "$x = 0").is_none(),
        "should reject: variable has read-write access ($x++)"
    );
}

// ── String literal RHS ──────────────────────────────────────────

#[test]
fn inline_string_literal() {
    let content = r#"<?php
function foo() {
    $msg = 'hello world';
    echo $msg;
}
"#;
    let edits = run_inline(content, "$msg = 'hello world'").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("echo 'hello world';"),
        "string literal should be inlined: got:\n{}",
        result
    );
}

// ── Pure expression helpers ─────────────────────────────────────

#[test]
fn side_effect_detection_literals_are_pure() {
    // This is implicitly tested via inline_string_literal and
    // inline_variable_multiple_reads, but we also verify the helper
    // accepts property access with multiple reads.
    let content = r#"<?php
function foo($obj) {
    $x = $obj->name;
    echo $x;
    return $x;
}
"#;
    assert!(
        run_inline(content, "$x = $obj->name").is_some(),
        "pure property access should be inlinable with multiple reads"
    );
}

// ── Inline in namespace ─────────────────────────────────────────

#[test]
fn inline_in_namespaced_function() {
    let content = r#"<?php
namespace App;

function bar() {
    $val = 123;
    return $val;
}
"#;
    let edits = run_inline(content, "$val = 123").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("return 123;"),
        "should inline in namespaced function: got:\n{}",
        result
    );
}

// ── new expression is side-effectful ────────────────────────────

#[test]
fn reject_new_with_multiple_reads() {
    let content = r#"<?php
function foo() {
    $obj = new stdClass();
    echo $obj;
    return $obj;
}
"#;
    assert!(
        run_inline(content, "$obj = new stdClass()").is_none(),
        "should reject: `new` is side-effectful with multiple reads"
    );
}

#[test]
fn allow_new_with_single_read() {
    let content = r#"<?php
function foo() {
    $obj = new stdClass();
    return $obj;
}
"#;
    assert!(
        run_inline(content, "$obj = new stdClass()").is_some(),
        "should allow: `new` with single read"
    );
}

// ── String interpolation ────────────────────────────────────────

#[test]
fn inline_with_string_interpolation() {
    let content = r#"<?php
class OrderProcessor {
    public function processOrder(Order $order): string {
        $total = $order->getTotal();
        return "total {$total}";
    }
}
"#;
    assert!(
        run_inline(content, "$total = $order->getTotal()").is_some(),
        "should offer inline for variable read inside string interpolation"
    );
}

// ── Reassigned variable after earlier writes/read-writes ────────

#[test]
fn inline_reassigned_variable_after_array_appends() {
    // The variable has earlier writes ($badges = []) and read-writes
    // ($badges[] = ...), but the cursor is on a later reassignment
    // that overwrites the variable.  After that reassignment there is
    // only a single read (return $badges), so the inline is safe:
    // `return self::computeBadges($model, $badges);`
    let content = r#"<?php
class BadgeHelper {
    public static function getBadges($model, $lang): array {
        $badges = [];

        if ($model->isDerma()) {
            $badges[] = new BadgeViewModel('derma');
        }

        if ($model->isProHairCare()) {
            $badges[] = new BadgeViewModel('pro-hair');
        }

        $badges = self::computeBadges($model, $badges);

        return $badges;
    }
}
"#;
    let edits = run_inline(content, "$badges = self::computeBadges")
        .expect("action should be offered for reassigned variable");
    let result = apply_edits(content, &edits);
    assert!(
        !result.contains("$badges = self::computeBadges"),
        "assignment should be removed:\n{}",
        result
    );
    assert!(
        result.contains("return self::computeBadges($model, $badges);"),
        "return should inline the RHS:\n{}",
        result
    );
}

#[test]
fn reject_reassigned_variable_with_later_mutation() {
    // After the reassignment there is a read-write ($badges[] = ...),
    // so inlining is NOT safe.
    let content = r#"<?php
function getBadges($model) {
    $badges = [];
    $badges = self::computeBadges($model, $badges);
    $badges[] = new BadgeViewModel('extra');
    return $badges;
}
"#;
    assert!(
        run_inline(content, "$badges = self::computeBadges").is_none(),
        "should reject: variable has read-write access after the assignment"
    );
}

#[test]
fn reject_reassigned_variable_with_later_overwrite() {
    // After the reassignment there is another write, so inlining
    // would lose that overwrite.
    let content = r#"<?php
function getBadges($model) {
    $badges = [];
    $badges = self::computeBadges($model, $badges);
    $badges = array_unique($badges);
    return $badges;
}
"#;
    assert!(
        run_inline(content, "$badges = self::computeBadges").is_none(),
        "should reject: variable has another write after the assignment"
    );
}

#[test]
fn inline_in_closure_body() {
    let content = r#"<?php
function foo() {
    $name = 'outer';
    $fn = function () {
        $name = getName();
        return $name;
    };
    return $name;
}
"#;
    let edits = run_inline(content, "$name = getName()").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(
        result.contains("        return getName();"),
        "closure read should be inlined:\n{}",
        result
    );
    assert!(
        result.contains("$name = 'outer';") && result.contains("    return $name;\n}"),
        "the function's own variable should be untouched:\n{}",
        result
    );
}

// ── Reads that have to stay a variable ──────────────────────────

#[test]
fn reject_by_reference_argument_to_builtin() {
    let content = r#"<?php
function foo() {
    $x = [3, 1];
    sort($x);
    return 1;
}
"#;
    let backend = create_test_backend_with_full_stubs();
    assert!(run_inline_with(&backend, content, "$x = [3, 1]").is_none());
}

#[test]
fn reject_by_reference_argument_to_user_function() {
    let content = r#"<?php
function push(array &$items): void {}
function foo() {
    $x = [3, 1];
    push($x);
    return 1;
}
"#;
    assert!(run_inline(content, "$x = [3, 1]").is_none());
}

#[test]
fn reject_isset_and_empty_operands() {
    for read in ["isset($x['k'])", "empty($x)"] {
        let content =
            format!("<?php\nfunction foo() {{\n    $x = ['k' => 1];\n    return {read};\n}}\n");
        assert!(run_inline(&content, "$x = ").is_none(), "{read}");
    }
}

#[test]
fn allow_read_in_isset_index() {
    let content = r#"<?php
function foo(array $a) {
    $k = 'key';
    return isset($a[$k]);
}
"#;
    let edits = run_inline(content, "$k = 'key'").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(result.contains("return isset($a['key']);"), "{result}");
}

#[test]
fn reject_foreach_by_reference_over_the_variable() {
    let content = r#"<?php
function foo() {
    $x = [1, 2];
    foreach ($x as &$v) {
        $v++;
    }
    return 1;
}
"#;
    assert!(run_inline(content, "$x = [1, 2]").is_none());
}

#[test]
fn reject_class_name_of_new() {
    let content = r#"<?php
function foo() {
    $class = Foo::class;
    return new $class();
}
"#;
    assert!(run_inline(content, "$class = Foo::class").is_none());
}

#[test]
fn reject_read_captured_by_arrow_function() {
    let content = r#"<?php
function foo() {
    $x = 1;
    $f = fn() => $x;
    return $f() + $x;
}
"#;
    assert!(run_inline(content, "$x = 1").is_none());
}

// ── Reads the assignment does not always reach ──────────────────

#[test]
fn reject_read_after_conditional_assignment() {
    let content = r#"<?php
function foo($c) {
    if ($c) {
        $x = 1;
    }
    return $x;
}
"#;
    assert!(run_inline(content, "$x = 1").is_none());
}

#[test]
fn reject_read_by_the_next_loop_iteration() {
    let content = r#"<?php
function foo(array $items) {
    $x = 0;
    foreach ($items as $i) {
        echo $x;
        $x = $i;
        echo $x;
    }
}
"#;
    assert!(run_inline(content, "$x = $i").is_none());
}

#[test]
fn inline_read_inside_a_loop_after_the_assignment() {
    let content = r#"<?php
function foo(array $items) {
    foreach ($items as $i) {
        $x = $i * 2;
        echo $x;
    }
}
"#;
    let edits = run_inline(content, "$x = $i * 2").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(result.contains("echo ($i * 2);"), "{result}");
}

#[test]
fn reject_variable_bound_by_reference_static_or_global() {
    for (setup, cursor) in [
        ("foreach ($items as &$x) {\n    }\n    $x = 1;", "$x = 1"),
        ("$r = &$x;\n    $x = 1;", "$x = 1"),
        ("global $x;\n    $x = 1;", "$x = 1"),
        ("static $x;\n    $x = 1;", "$x = 1"),
    ] {
        let content =
            format!("<?php\nfunction foo(array $items) {{\n    {setup}\n    return $x;\n}}\n");
        assert!(run_inline(&content, cursor).is_none(), "{setup}");
    }
    let content = "<?php\nfunction foo(&$x) {\n    $x = 1;\n    return $x;\n}\n";
    assert!(
        run_inline(content, "$x = 1").is_none(),
        "by-reference parameter"
    );
}

// ── What the value reads changes in between ─────────────────────

#[test]
fn reject_value_whose_variable_changes_later_in_the_loop() {
    let content = r#"<?php
function foo(array $items, int $a) {
    $b = $a;
    foreach ($items as $i) {
        echo $b;
        $a++;
    }
}
"#;
    assert!(run_inline(content, "$b = $a").is_none());
}

#[test]
fn reject_value_whose_variable_is_passed_by_reference() {
    let content = r#"<?php
function bump(int &$n): void {}
function foo(int $a) {
    $b = $a;
    bump($a);
    return $b;
}
"#;
    assert!(run_inline(content, "$b = $a").is_none());
}

#[test]
fn allow_value_whose_variable_changes_after_the_last_read() {
    let content = r#"<?php
function foo(int $a) {
    $b = $a;
    echo $b;
    $a = 2;
    return $a;
}
"#;
    let edits = run_inline(content, "$b = $a").expect("action should be offered");
    let result = apply_edits(content, &edits);
    assert!(result.contains("    echo $a;\n    $a = 2;"), "{result}");
}

#[test]
fn reject_value_whose_member_changes_in_between() {
    for (value, between) in [
        ("$this->value", "$this->value = $next;"),
        ("$this->value", "$other->value++;"),
        ("$this->value", "unset($this->value);"),
        ("$this->value", "$this->{$name} = 1;"),
        ("$this->value", "[$this->value, $b] = [1, 2];"),
        ("$this->items", "$this->items[] = 1;"),
        ("$this->items[0]", "$this->items = [];"),
        ("self::$count", "self::$count++;"),
        ("static::$count", "Foo::$count = 2;"),
        ("$collection[0]", "$other[0] = 2;"),
        ("$this->value", "$this->reset();"),
        ("$this->value", "reset_all();"),
        ("$this->value", "new Foo();"),
        ("$this->getValue()", "$this->other = 1;"),
        ("$this->getValue()", "log_it();"),
    ] {
        let content = format!(
            "<?php\nclass A {{\n    public function swap($next, $other, $collection, $name) {{\n        $old = {value};\n        {between}\n        return $old;\n    }}\n}}\n"
        );
        assert!(
            run_inline(&content, "$old = ").is_none(),
            "{value} across {between}"
        );
    }
}

#[test]
fn reject_value_whose_member_changes_later_in_the_loop() {
    let content = r#"<?php
class A {
    public function run(array $items) {
        $old = $this->value;
        foreach ($items as $i) {
            echo $old;
            $this->value = $i;
        }
    }
}
"#;
    assert!(run_inline(content, "$old = ").is_none());
}

#[test]
fn allow_value_whose_member_is_untouched_in_between() {
    for (value, between) in [
        ("$this->value", "$this->other = $next;"),
        ("self::$count", "self::$total = 2;"),
        ("$this->value", "$x = fn() => $this->reset();"),
        ("$this->getValue()", "$y = $next + 1;"),
        ("$this->items[0]", "$local = [1];"),
    ] {
        let content = format!(
            "<?php\nclass A {{\n    public function swap($next) {{\n        $old = {value};\n        {between}\n        return $old;\n    }}\n}}\n"
        );
        let result = inlined(&content, "$old = ");
        assert!(result.contains(&format!("return {value};")), "{result}");
    }
}

#[test]
fn allow_member_written_from_the_read() {
    let result = inlined(
        "<?php\nclass A {\n    public function bump() {\n        $old = $this->value;\n        $this->value = $old + 1;\n    }\n}\n",
        "$old = ",
    );
    assert!(
        result.contains("$this->value = $this->value + 1;"),
        "{result}"
    );

    let result = inlined(
        "<?php\nclass A {\n    public function swap($next) {\n        $old = $this->value;\n        $this->value = $next;\n        return $old;\n    }\n    public function first() {\n        $v = $this->value;\n        return compute($v);\n    }\n}\n",
        "$v = ",
    );
    assert!(result.contains("return compute($this->value);"), "{result}");
}

#[test]
fn reject_variables_reached_by_name() {
    for call in ["$$name = 2;", "get_defined_vars();", "extract($items);"] {
        let content = format!(
            "<?php\nfunction foo(array $items, string $name) {{\n    $x = 1;\n    {call}\n    return $x;\n}}\n"
        );
        assert!(run_inline(&content, "$x = 1").is_none(), "{call}");
    }
}

// ── Replacement text ────────────────────────────────────────────

fn inlined(content: &str, cursor_at: &str) -> String {
    let edits = run_inline(content, cursor_at).expect("action should be offered");
    apply_edits(content, &edits)
}

#[test]
fn parenthesizes_a_value_used_as_an_operand() {
    let result = inlined(
        "<?php\nfunction foo() {\n    $o = new Foo();\n    return $o->bar();\n}\n",
        "$o = new Foo()",
    );
    assert!(result.contains("return (new Foo())->bar();"), "{result}");

    let result = inlined(
        "<?php\nfunction foo() {\n    $n = -1;\n    return $n ** 2;\n}\n",
        "$n = -1",
    );
    assert!(result.contains("return (-1) ** 2;"), "{result}");

    let result = inlined(
        "<?php\nfunction foo() {\n    $f = function () {\n        return 1;\n    };\n    return $f();\n}\n",
        "$f = function",
    );
    assert!(result.contains("return (function () {"), "{result}");
    assert!(result.contains("})();"), "{result}");
}

#[test]
fn no_parens_for_a_whole_argument_or_return_value() {
    let result = inlined(
        "<?php\nfunction foo() {\n    $o = new Foo();\n    return $o;\n}\n",
        "$o = new Foo()",
    );
    assert!(result.contains("return new Foo();"), "{result}");

    let result = inlined(
        "<?php\nfunction foo() {\n    $n = !bar();\n    return baz($n);\n}\n",
        "$n = !bar()",
    );
    assert!(result.contains("return baz(!bar());"), "{result}");
}

#[test]
fn interpolates_a_variable_chain_or_refuses() {
    let result = inlined(
        "<?php\nfunction foo($user) {\n    $name = $user->name;\n    return \"hi {$name}\";\n}\n",
        "$name = ",
    );
    assert!(result.contains("return \"hi {$user->name}\";"), "{result}");

    for (value, read) in [
        ("'a'", "\"n $x\""),
        ("1", "\"n {$x}\""),
        ("bar()", "\"n {$x}\""),
        ("$y + 1", "\"n $x\""),
        ("1", "\"n $x[0]\""),
    ] {
        let content =
            format!("<?php\nfunction foo($y) {{\n    $x = {value};\n    return {read};\n}}\n");
        assert!(run_inline(&content, "$x = ").is_none(), "{value} in {read}");
    }
}

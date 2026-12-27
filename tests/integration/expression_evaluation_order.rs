//! An expression is evaluated in order, and each part of it sees what the
//! parts before it wrote: the right operand of `($a = g()) && $a->bar()`
//! reads the `$a` the left one assigned, the second item of `[$d++, $d]`
//! reads the incremented `$d`, and the first item of `[$b, $b = 1]` reads
//! the `$b` the second one has not replaced yet.

use crate::common::{create_test_backend, hover_at, hover_text, slow_diagnostic_messages};

/// The type hover reports for the variable on the line marked `// here`.
fn type_at_marker(php: &str) -> String {
    let backend = create_test_backend();
    let (line, text) = php
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("// here"))
        .expect("the source marks a line with `// here`");
    let column = text.find('$').expect("the marked line reads a variable") as u32 + 1;
    let hover = hover_at(&backend, "file:///test.php", php, line as u32, column)
        .expect("the variable hovers");
    let text = hover_text(&hover);

    text.lines()
        .find_map(|l| l.split_once(" = ").map(|(_, ty)| ty.trim().to_string()))
        .unwrap_or_else(|| panic!("no type in hover: {text}"))
}

fn unknown_members(php: &str) -> Vec<String> {
    slow_diagnostic_messages(
        &create_test_backend(),
        "file:///evaluation_order.php",
        php,
        "unknown_member",
    )
}

const FOO: &str = r#"<?php
class Foo { public function bar(): bool { return true; } }
function g(): ?Foo { return null; }
"#;

// ─── A write on the left of `&&` / `||` ─────────────────────────────────────

#[test]
fn the_right_operand_reads_what_the_left_one_assigned() {
    let cases = [
        ("if condition", "if (($a = g()) && $a->nope()) {}"),
        (
            "compared against null",
            "if (($a = g()) !== null && $a->nope()) {}",
        ),
        ("assignment", "$ok = ($a = g()) && $a->nope(); echo $ok;"),
        ("expression statement", "($a = g()) && $a->nope();"),
        ("while condition", "while (($a = g()) && $a->nope()) {}"),
        ("`||`", "if (!($a = g()) || $a->nope()) {}"),
        ("later operand", "if (true && ($a = g()) && $a->nope()) {}"),
        (
            "elseif condition",
            "if (rand()) {} elseif (($a = g()) && $a->nope()) {}",
        ),
    ];
    for (position, statement) in cases {
        let php = format!("{FOO}function t(): void {{ {statement} }}\n");
        let diagnostics = unknown_members(&php);
        assert!(
            diagnostics.iter().any(|d| d.contains("::nope()")),
            "{position}: expected `nope` to be reported on `Foo`, got {diagnostics:?}"
        );
    }
}

#[test]
fn the_right_operand_does_not_read_the_value_the_left_one_replaced() {
    let php = format!("{FOO}function t(Foo $a): void {{ if (($a = 1) && $a->bar()) {{}} }}\n");
    let diagnostics = slow_diagnostic_messages(
        &create_test_backend(),
        "file:///evaluation_order.php",
        &php,
        "scalar_member_access",
    );
    assert!(
        diagnostics.iter().any(|d| d.ends_with(" on 1")),
        "`$a` is `1` on the right, not the `Foo` it replaced: {diagnostics:?}"
    );
}

#[test]
fn an_item_reads_what_an_earlier_item_assigned() {
    let php =
        format!("{FOO}function t(): void {{ $x = [$b = new Foo(), $b->nope()]; echo $x; }}\n");
    let diagnostics = unknown_members(&php);
    assert!(
        diagnostics.iter().any(|d| d.contains("::nope()")),
        "{diagnostics:?}"
    );
}

// ─── What an operand proved, and what came after it ─────────────────────────

#[test]
fn a_later_operand_s_write_replaces_an_earlier_operand_s_narrowing() {
    let php = r#"<?php
class Foo {}
class Bar {}
function make(): Bar { return new Bar(); }
function t(mixed $x): void {
    if ($x instanceof Foo && ($x = make())) {
        $x; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "Bar");
}

#[test]
fn a_call_that_changes_its_receiver_drops_what_an_earlier_operand_proved() {
    let php = r#"<?php
class Foo {}
function needFoo(Foo $f): bool { return true; }
class Holder {
    public ?Foo $a = null;
    /** @phpstan-impure */
    public function reset(): bool { $this->a = null; return true; }
    public function kept(): void {
        if ($this->a !== null && needFoo($this->a)) {}
    }
    public function dropped(): void {
        if ($this->a !== null && $this->reset() && needFoo($this->a)) {}
    }
}
"#;
    let diagnostics = slow_diagnostic_messages(
        &create_test_backend(),
        "file:///evaluation_order.php",
        php,
        "type_mismatch_argument",
    );
    assert_eq!(
        diagnostics.len(),
        1,
        "only the operand after `reset()` reads the nullable property: {diagnostics:?}"
    );
    assert!(diagnostics[0].contains("?Foo"), "{diagnostics:?}");
}

#[test]
fn a_ternary_arm_reads_what_an_earlier_item_assigned() {
    let php = r#"<?php
function needInt(int $i): void {}
function t(): void {
    $x = 'a';
    $r = [$x = 1, $x > 0 ? needInt($x) : 0];
    echo count($r);
}
"#;
    let diagnostics = slow_diagnostic_messages(
        &create_test_backend(),
        "file:///evaluation_order.php",
        php,
        "type_mismatch_argument",
    );
    assert!(
        diagnostics.is_empty(),
        "the arm reads the `1` the first item wrote, not the `'a'` before it: {diagnostics:?}"
    );
}

#[test]
fn a_call_nested_in_an_expression_writes_through_its_reference_parameters() {
    let statement = r#"<?php
function t(string $s): void {
    preg_match('/^(\d+)$/', $s, $m);
    $m; // here
}
"#;
    let nested = r#"<?php
function t(string $s): void {
    $found = [preg_match('/^(\d+)$/', $s, $m), 1];
    $m; // here
}
"#;
    assert_eq!(type_at_marker(nested), type_at_marker(statement));
}

#[test]
fn what_an_operand_proved_stays_inside_its_condition() {
    let php = r#"<?php
class Foo {}
function needFoo(Foo $f): bool { return true; }
function both(bool $a, bool $b): void {}
function t(?Foo $a, bool $x): void {
    both($a instanceof Foo && $x, needFoo($a));
}
"#;
    let diagnostics = slow_diagnostic_messages(
        &create_test_backend(),
        "file:///evaluation_order.php",
        php,
        "type_mismatch_argument",
    );
    assert_eq!(
        diagnostics.len(),
        1,
        "the second argument reads `$a` unnarrowed: {diagnostics:?}"
    );
}

#[test]
fn the_value_a_var_docblock_retypes_is_read_as_it_was() {
    for docblock in ["/** @var Inner */", "/** @var Inner $node */"] {
        let php = format!(
            r#"<?php
class Inner {{}}
class Outer {{ public Inner $inner; }}
function t(Outer $node): void {{
    {docblock}
    $node = $node->inner;
}}
"#
        );
        let backend = create_test_backend();
        let diagnostics = slow_diagnostic_messages(
            &backend,
            "file:///evaluation_order.php",
            &php,
            "unknown_member",
        );
        assert!(
            diagnostics.is_empty(),
            "{docblock}: `$node->inner` reads the `Outer` the write replaces: {diagnostics:?}"
        );
    }
}

// ─── `++` / `--` inside an expression ───────────────────────────────────────

#[test]
fn a_postfix_increment_yields_the_old_value_and_leaves_the_new_one() {
    let php = r#"<?php
function t(): void {
    $d = 1;
    $e = [$d++, $d];
    $e; // here
}
"#;
    assert_eq!(type_at_marker(php), "array{1, 2}");
}

#[test]
fn every_step_reads_the_one_before_it() {
    let php = r#"<?php
function t(): void {
    $f = 5;
    $g = [$f--, $f, --$f, $f];
    $g; // here
}
"#;
    assert_eq!(type_at_marker(php), "array{5, 4, 3, 3}");
}

#[test]
fn an_increment_in_an_argument_is_in_force_after_the_call() {
    let php = r#"<?php
function takes(int $n): void {}
function t(): void {
    $i = 1;
    takes($i++);
    $i; // here
}
"#;
    assert_eq!(type_at_marker(php), "2");
}

// ─── A read before a later write ────────────────────────────────────────────

#[test]
fn an_item_reads_the_value_a_later_item_replaces() {
    let php = r#"<?php
function t(): void {
    $b = 'x';
    $h = [$b, $b = 1, $b + 1];
    $h; // here
}
"#;
    assert_eq!(type_at_marker(php), "array{'x', 1, 2}");
}

// ─── Conditional writes ─────────────────────────────────────────────────────

#[test]
fn the_right_operand_of_a_coalesce_may_not_run() {
    let php = r#"<?php
function t(?int $x): void {
    $y = 'a';
    $z = $x ?? ($y = 1);
    $y; // here
}
"#;
    assert_eq!(type_at_marker(php), "'a'|1");
}

#[test]
fn what_the_coalesce_fallback_learned_ends_with_the_coalesce() {
    // The fallback runs where `$a` was null, but a call on the whole
    // coalesce reads the scope after it, where `$a` is still nullable.
    let php = format!("{FOO}function t(?Foo $a): bool {{ return ($a ?? new Foo())->bar(); }}\n");
    let diagnostics = slow_diagnostic_messages(
        &create_test_backend(),
        "file:///evaluation_order.php",
        &php,
        "scalar_member_access",
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

#[test]
fn a_do_while_condition_writes_before_the_loop_exits() {
    let php = r#"<?php
class Foo {}
function g(): ?Foo { return null; }
function t(): void {
    do {
    } while (($x = g()) !== null);
    $x; // here
}
"#;
    assert_eq!(type_at_marker(php), "null");
}

// ─── Every part PHP evaluates is walked ─────────────────────────────────────

/// What `$i`, `0` going in, holds after `statement`.
fn counter_after(statement: &str) -> String {
    let php = format!(
        r#"<?php
class Counter {{
    const A = 1;
    public int $count = 0;
    /** @var list<int> */
    public array $items = [1, 2];
    public static int $total = 0;
    public function get(int $x = 0): int {{ return 1; }}
    public static function make(int $x = 0): int {{ return 1; }}
}}
/**
 * @param list<Counter> $counters
 * @param list<class-string<Counter>> $classes
 * @param list<string> $names
 */
function t(Counter $c, ?Counter $maybe, array $counters, array $classes, array $names): void {{
    $i = 0;
    {statement}
    $i; // here
}}
"#
    );
    type_at_marker(&php)
}

fn assert_counter_after(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(statement, expected)| {
            let actual = counter_after(statement);
            (actual != *expected).then(|| format!("{statement} gave {actual}, not {expected}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_computed_member_name_is_evaluated() {
    assert_counter_after(&[
        ("echo $c->{$names[$i++]};", "1"),
        ("$c->{$names[$i++]}();", "1"),
        ("$c->{$names[$i++]}($i++);", "2"),
        ("$f = $c->{$names[$i++]}(...);", "1"),
        ("echo Counter::${$names[$i++]};", "1"),
        ("Counter::{$names[$i++]}();", "1"),
        ("echo Counter::{$names[$i++]};", "1"),
        ("if ($c->{$names[$i++]}) {}", "1"),
        ("echo ${$names[$i++]};", "1"),
    ]);
}

#[test]
fn a_nullsafe_member_name_may_not_run() {
    assert_counter_after(&[
        ("echo $maybe?->{$names[$i++]};", "0|1"),
        ("$maybe?->{$names[$i++]}();", "0|1"),
        ("$maybe?->{$names[$i++]}($i++);", "0|2"),
    ]);
}

#[test]
fn a_computed_class_is_evaluated() {
    assert_counter_after(&[
        ("echo $classes[$i++]::$total;", "1"),
        ("$classes[$i++]::$total++;", "1"),
        ("$classes[$i++]::make($i++);", "2"),
        ("$f = $classes[$i++]::make(...);", "1"),
        ("echo $classes[$i++]::A;", "1"),
        ("$o = new $classes[$i++];", "1"),
        ("$o = new $classes[$i++]($i++);", "2"),
    ]);
}

#[test]
fn a_write_evaluates_what_finds_its_target() {
    assert_counter_after(&[
        ("$c->{$names[$i++]} = 5;", "1"),
        ("$c->{$names[$i++]} += 5;", "1"),
        ("$classes[$i++]::$total = 5;", "1"),
        ("$counters[$i++]->count = 5;", "1"),
        ("$counters[$i++]->items[$i++] = 5;", "2"),
        ("$counters[$i++]->items[$i++]++;", "2"),
        ("$counters[$i++]->items[] = 5;", "1"),
        ("$x = ($counters[$i++]->count = 5);", "1"),
        ("[$counters[$i++]->count, $names[$i++]] = [1, 'a'];", "2"),
        ("[$names[$i++] => $x] = ['a' => 1];", "1"),
        ("unset($counters[$i++]);", "1"),
    ]);
}

#[test]
fn the_value_written_reads_what_finding_its_target_wrote() {
    let php = r#"<?php
class Counter { public int $count = 0; }
/** @param list<Counter> $counters */
function t(array $counters): void {
    $i = 0;
    $counters[$i++]->count = $x = $i;
    $x; // here
}
"#;
    assert_eq!(type_at_marker(php), "1");
}

#[test]
fn constructs_and_strings_evaluate_their_operands() {
    assert_counter_after(&[
        ("print $names[$i++];", "1"),
        ("$x = isset($names[$i++]);", "1"),
        ("$x = isset($names[0], $names[$i++]);", "0|1"),
        ("$x = empty($names[$i++]);", "1"),
        ("$x = clone $counters[$i++];", "1"),
        ("$x = \"{$names[$i++]} {$names[$i++]}\";", "2"),
        ("$x = new class($i++) {};", "1"),
        ("$x = $names[$i++] |> strlen(...);", "1"),
    ]);
}

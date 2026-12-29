//! What a branch knows about a value from the test that led into it: the
//! `case` labels of a `switch`, a ternary tested as a condition, a check on
//! an assignment, the falsy side of a truthiness check, an `instanceof`
//! check a union can pass through a subclass, the tag of a union of array
//! shapes, and `is_callable()` on a class alternative.
//!
//! Each case hovers the variable at the `$x; // here` line and compares
//! the type the hover reports.

use crate::common::{collect_diagnostics_with, create_test_backend, hover_at, hover_text};
use phpantom_lsp::Backend;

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

// ─── a type check on a truthy value of unknown type ─────────────────────────

#[test]
fn a_type_check_on_a_truthy_value_leaves_the_truthy_part_of_what_it_accepts() {
    for (check, expected) in [
        ("is_array($v)", "non-empty-array"),
        ("is_string($v)", "non-falsy-string"),
        ("is_int($v)", "int<min, -1>|int<1, max>"),
        ("is_bool($v)", "true"),
        ("is_object($v)", "object"),
        ("!is_object($v)", "non-empty-mixed"),
        ("is_null($v)", "never"),
    ] {
        for truthy in ["!empty($v)", "$v"] {
            let php = format!(
                "<?php\nfunction f($v): void {{\n    if ({truthy} && {check}) {{\n        $v; // here\n    }}\n}}\n"
            );
            assert_eq!(type_at_marker(&php), expected, "{truthy} && {check}");
        }
    }
}

#[test]
fn a_type_check_on_a_truthy_value_keeps_its_branch_reachable() {
    for check in [
        "is_array",
        "is_string",
        "is_int",
        "is_callable",
        "is_numeric",
    ] {
        let php = format!(
            "<?php\nfunction f($v, $c): void {{\n    if (!empty($v) && {check}($v)) {{\n        $d = null;\n        if ($c) {{ $d = 'x'; }}\n        $d; // here\n    }}\n}}\n"
        );
        assert_eq!(type_at_marker(&php), "null|'x'", "{check}");
    }
}

// ─── switch ─────────────────────────────────────────────────────────────────

#[test]
fn a_group_of_case_labels_keeps_each_value_they_name() {
    let php = r#"<?php
/** @param 'a'|'b'|'c' $s */
function f(string $s): void {
    switch ($s) {
        case 'a':
        case 'b':
            $s; // here
            break;
    }
}
"#;
    assert_eq!(type_at_marker(php), "'a'|'b'");
}

#[test]
fn the_default_arm_drops_every_value_a_label_names() {
    let php = r#"<?php
/** @param 'a'|'b'|'c' $s */
function f(string $s): void {
    switch ($s) {
        case 'a':
            break;
        default:
            $s; // here
            break;
        case 'b':
            break;
    }
}
"#;
    assert_eq!(type_at_marker(php), "'c'");
}

#[test]
fn a_case_label_compares_loosely() {
    let php = r#"<?php
/** @param 1|2|'x' $s */
function f($s): void {
    switch ($s) {
        case '1':
            $s; // here
            break;
    }
}
"#;
    assert_eq!(type_at_marker(php), "1");
}

#[test]
fn an_arm_the_previous_one_falls_into_is_not_narrowed() {
    let php = r#"<?php
/** @param 'a'|'b' $s */
function f(string $s): void {
    switch ($s) {
        case 'a':
            echo 'a';
        case 'b':
            $s; // here
            break;
    }
}
"#;
    assert_eq!(type_at_marker(php), "'a'|'b'");
}

#[test]
fn a_case_label_that_is_not_a_literal_leaves_the_subject_alone() {
    let php = r#"<?php
/** @param 'a'|'b' $s */
function f(string $s, string $other): void {
    switch ($s) {
        case $other:
            $s; // here
            break;
    }
}
"#;
    assert_eq!(type_at_marker(php), "'a'|'b'");
}

#[test]
fn a_case_that_always_exits_is_ruled_out_after_the_switch() {
    let php = r#"<?php
/** @param 'a'|'b'|'c' $s */
function f(string $s): void {
    switch ($s) {
        case 'a':
            return;
    }
    $s; // here
}
"#;
    assert_eq!(type_at_marker(php), "'b'|'c'");
}

#[test]
fn a_case_label_is_tested_where_the_labels_above_it_failed() {
    let php = r#"<?php
function f(int|string $x, bool $flag): void {
    switch (true) {
        case is_int($x):
            break;
        case $flag:
            $x; // here
            break;
    }
}
"#;
    assert_eq!(type_at_marker(php), "string");
}

#[test]
fn an_arm_fallen_into_starts_from_what_the_arm_above_left() {
    let php = r#"<?php
/** @param 1|2|3 $i */
function f(int $i): void {
    switch ($i) {
        case 1:
            $y = 'one';
        case 2:
            $y = 'two';
            break;
        default:
            $y = 'other';
    }
    $y; // here
}
"#;
    assert_eq!(type_at_marker(php), "'two'|'other'");
}

#[test]
fn an_empty_default_still_reaches_the_code_after_the_switch() {
    let php = r#"<?php
/** @param 1|2|3 $i */
function f(int $i): void {
    switch ($i) {
        case 1:
            return;
        default:
    }
    $i; // here
}
"#;
    assert_eq!(type_at_marker(php), "2|3");
}

#[test]
fn the_switch_subject_keeps_what_it_assigns() {
    let php = r#"<?php
function next_id(): ?int { return null; }
function f(): void {
    switch ($x = next_id()) {
        default:
            break;
    }
    $x; // here
}
"#;
    assert_eq!(type_at_marker(php), "?int");
}

// ─── A ternary tested as a condition ────────────────────────────────────────

#[test]
fn a_ternary_of_checks_holds_where_the_arm_that_ran_did() {
    let php = r#"<?php
function f(int|string|float $v, bool $b): void {
    if ($b ? is_int($v) : is_string($v)) {
        $v; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "int|string");
}

#[test]
fn a_failed_ternary_of_checks_rules_out_neither_arm_on_its_own() {
    let php = r#"<?php
function f(int|string|null $v, bool $b): void {
    if ($b ? is_int($v) : is_string($v)) {
        return;
    }
    $v; // here
}
"#;
    assert_eq!(type_at_marker(php), "string|null|int");
}

#[test]
fn a_ternary_whose_other_arm_is_false_holds_only_where_its_check_did() {
    let php = r#"<?php
function f(int|string $v, bool $b): void {
    if ($b ? is_int($v) : false) {
        $v; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "int");
}

#[test]
fn a_short_ternary_of_checks_holds_where_either_side_did() {
    let php = r#"<?php
function f(int|string|null $v): void {
    assert(is_int($v) ?: is_string($v));
    $v; // here
}
"#;
    assert_eq!(type_at_marker(php), "int|string");
}

// ─── A check on an assignment ───────────────────────────────────────────────

#[test]
fn a_check_on_an_assignment_narrows_the_value_it_copied() {
    let php = r#"<?php
function f(?int $val): void {
    if (($copy = $val) !== null) {
        $val; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "int");
}

#[test]
fn a_check_on_an_assignment_through_its_own_target_leaves_the_path_alone() {
    let php = r#"<?php
class Node { public ?Node $parent = null; }
function f(Node $node): void {
    if (($node = $node->parent) !== null) {
        $parent = $node->parent;
        $parent; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "?Node");
}

#[test]
fn gettype_compared_with_a_variable_of_type_names_narrows_to_those_types() {
    let php = r#"<?php
function f(int|float|string $value, bool $b): void {
    $types = $b ? 'integer' : 'string';
    if (gettype($value) === $types) {
        $value; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "int|string");
}

// ─── Joining the branches again ─────────────────────────────────────────────

#[test]
fn a_join_keeps_an_int_beside_a_float_and_an_object() {
    let php = r#"<?php
function f(int|float|string|object $v): void {
    if (is_int($v)) {
        $x = 1;
    }
    $v; // here
}
"#;
    assert_eq!(type_at_marker(php), "float|string|object|int");
}

// ─── Falsy branch ───────────────────────────────────────────────────────────

#[test]
fn a_negated_truthiness_check_leaves_only_the_falsy_part() {
    let php = r#"<?php
class Foo {}
/** @param Foo|null $a */
function f($a): void {
    if (!$a) {
        $a; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "null");
}

#[test]
fn empty_leaves_only_the_falsy_part() {
    let php = r#"<?php
class Foo {}
/** @param Foo|false $a */
function f($a): void {
    if (empty($a)) {
        $a; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "false");
}

#[test]
fn a_class_string_is_never_falsy() {
    let php = r#"<?php
class Foo {}
/** @param class-string<Foo>|false $c */
function f($c): void {
    if ($c) {
    } else {
        $c; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "false");
}

// ─── instanceof through a subclass ──────────────────────────────────────────

#[test]
fn a_final_class_does_not_gain_an_interface_it_lacks() {
    let php = r#"<?php
final class Sealed {}
interface Tagged {}
/** @param Sealed|Tagged $x */
function f($x): void {
    if ($x instanceof Tagged) {
        $x; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "Tagged");
}

#[test]
fn a_subclass_of_the_checked_interface_narrows_its_half_to_the_class() {
    let php = r#"<?php
interface Animal {}
class Dog implements Animal {}
class Cat {}
/** @param Cat|Animal $x */
function f($x): void {
    if ($x instanceof Dog) {
        $x; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "Dog");
}

// ─── tagged unions of shapes ────────────────────────────────────────────────

#[test]
fn a_loose_tag_comparison_keeps_the_matching_shape() {
    let php = r#"<?php
/** @param array{type: 'a', a: string}|array{type: 'b', b: string} $in */
function f(array $in): void {
    if ($in['type'] == 'a') {
        $in; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "array{type: 'a', a: string}");
}

#[test]
fn the_default_arm_of_a_tag_switch_drops_every_named_shape() {
    let php = r#"<?php
/** @param array{type: 'a', a: string}|array{type: 'b', b: int}|array{type: 'c', c: bool} $in */
function f(array $in): void {
    switch ($in['type']) {
        case 'a':
        case 'b':
            break;
        default:
            $in; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "array{type: 'c', c: bool}");
}

#[test]
fn a_tag_whose_entry_is_not_a_literal_keeps_the_shape() {
    let php = r#"<?php
/** @param array{type: 'a', a: string}|array{type: string, other: int} $in */
function f(array $in): void {
    if ($in['type'] === 'a') {
        $in; // here
    }
}
"#;
    assert_eq!(
        type_at_marker(php),
        "array{type: 'a', a: string}|array{type: 'a', other: int}"
    );
}

#[test]
fn instanceof_on_an_entry_drops_the_shapes_whose_entry_is_a_scalar() {
    let php = r#"<?php
class Foo {}
/** @param array{0: string}|array{0: Foo} $items */
function f(array $items): void {
    if ($items[0] instanceof Foo) {
        $items; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "array{0: Foo}");
}

#[test]
fn a_scalar_check_on_an_entry_drops_the_shapes_whose_entry_is_an_object() {
    let php = r#"<?php
class Foo {}
/** @param array{0: string}|array{0: Foo} $items */
function f(array $items): void {
    if (is_string($items[0])) {
        $items; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "array{0: string}");
}

#[test]
fn instanceof_on_an_entry_keeps_the_shapes_whose_entry_is_an_interface() {
    let php = r#"<?php
class Foo {}
interface Bar {}
/** @param array{0: string}|array{0: Bar} $items */
function f(array $items): void {
    if ($items[0] instanceof Foo) {
        $items; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "array{0: Bar&Foo}");
}

#[test]
fn instanceof_on_a_variable_entry_drops_the_shapes_with_no_object_entry() {
    let php = r#"<?php
class Foo {}
/** @param array{name: string}|array{item: Foo} $items */
function f(array $items, string $k): void {
    if ($items[$k] instanceof Foo) {
        $items; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "array{item: Foo}");
}

#[test]
fn a_null_check_on_an_entry_keeps_the_shapes_whose_entry_is_optional() {
    let php = r#"<?php
/** @param array{kind: 'a', v?: string}|array{kind: 'b', v: int}|array{kind: 'c', v: null} $items */
function f(array $items): void {
    if ($items['v'] === null) {
        $items; // here
    }
}
"#;
    assert_eq!(
        type_at_marker(php),
        "array{kind: 'a', v?: string}|array{kind: 'c', v: null}"
    );
}

// ─── is_callable() ──────────────────────────────────────────────────────────

#[test]
fn is_callable_keeps_a_class_that_declares_invoke() {
    let php = r#"<?php
class Handler { public function __invoke(): int { return 1; } }
final class Plain {}
/** @param Handler|Plain|string $h */
function f($h): void {
    if (is_callable($h)) {
        $h; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "Handler|callable-string");
}

#[test]
fn is_callable_narrows_a_string_to_callable_string() {
    let php = r#"<?php
function f(string $c): void {
    if (is_callable($c)) {
        $c; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "callable-string");
}

#[test]
fn is_callable_leaves_a_string_after_the_branch() {
    let php = r#"<?php
function f(string $c): void {
    if (is_callable($c)) {
        $c;
    }
    $c; // here
}
"#;
    assert_eq!(type_at_marker(php), "string");
}

#[test]
fn a_failed_is_callable_drops_a_callable_string() {
    let php = r#"<?php
/** @param callable-string|int $c */
function f($c): void {
    if (!is_callable($c)) {
        $c; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "int");
}

#[test]
fn is_callable_finds_invoke_on_a_parent() {
    let php = r#"<?php
abstract class Base { public function __invoke(): int { return 1; } }
final class Child extends Base {}
/** @param Child|int $h */
function f($h): void {
    if (is_callable($h)) {
        $h; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "Child");
}

// ─── null tests on unions of non-null values ────────────────────────────────

#[test]
fn a_not_null_test_on_a_union_of_values_applies_what_the_join_recorded() {
    let php = r#"<?php
class Node {}
class A extends Node {}
class B extends Node {}
function takesAorB(A|B $x): void {}
function f(Node $node): void {
    if ($node instanceof A) {
        $kind = 'a';
    } elseif ($node instanceof B) {
        $kind = 'b';
    } else {
        $kind = null;
    }
    if ($kind !== null) {
        takesAorB($node);
    }
}
"#;
    let diagnostics = collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_argument_type_diagnostics,
    );
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
}

// ─── arrays beside a class ──────────────────────────────────────────────────

/// The two sides of each check join back into the declared array, as they do
/// for an array on its own. Kept apart, every check would double the
/// alternatives, and this many would never finish.
#[test]
fn checks_on_the_keys_of_an_array_beside_a_class_join_back() {
    let checks: String = (0..40)
        .map(|i| format!("    if (!empty($p['k{i}'])) {{ echo 1; }}\n"))
        .collect();
    for (declared, expected) in [
        ("Row|array<string, mixed>", "Row|array<string, mixed>"),
        (
            "Row|array<string, mixed>|null",
            "Row|null|array<string, mixed>",
        ),
    ] {
        let php = format!(
            "<?php\nclass Row {{}}\n/** @param {declared} $p */\nfunction f($p): void {{\n{checks}    $p; // here\n}}\n"
        );
        assert_eq!(type_at_marker(&php), expected);
    }
}

/// Reading a key of an object could give anything, which says nothing
/// against the array that the value may be instead.
#[test]
fn a_check_on_a_key_keeps_the_array_beside_a_class() {
    for check in ["isset($p['k'])", "!empty($p['k'])"] {
        let php = format!(
            "<?php\nclass Row {{}}\n/** @param Row|array<string, int> $p */\nfunction f($p): void {{\n    if ({check}) {{\n        $p; // here\n    }}\n}}\n"
        );
        assert_eq!(
            type_at_marker(&php),
            "Row|array{k: int, ...<string, int>}",
            "{check}"
        );
    }
}

/// No integer is an object, however closely its range is known.
#[test]
fn an_asserted_class_rules_out_an_integer_range() {
    let php = r#"<?php
class Failure {}
/** @phpstan-assert-if-true Failure $x */
function isFailure(mixed $x): bool { return $x instanceof Failure; }
function count_rows(): int { return 1; }
function f(bool $c): void {
    if ($c) {
        $v = count_rows();
        if (!$v) { return; }
    } else {
        $v = new Failure();
    }
    if (isFailure($v)) {
        $v; // here
    }
}
"#;
    assert_eq!(type_at_marker(php), "Failure");
}

//! A function, method or closure whose whole body is one type check
//! narrows the argument it is called with, the way the check itself would
//! have and the way an `@phpstan-assert-if-true` tag does.

use crate::common::{
    assert_assigned_types, create_psr4_workspace, create_test_backend, slow_diagnostic_messages,
};

#[test]
fn a_function_narrows_in_both_branches() {
    assert_assigned_types(
        r#"<?php
namespace App;
class Pen {}
class Ink {}
function isPen(mixed $v): bool { return $v instanceof Pen; }
function isNotPen(mixed $v): bool { return !($v instanceof Pen); }
function isAPen(mixed $v): bool { return is_a($v, Pen::class); }
function isNumber(mixed $v): bool { return is_int($v); }
function isNumberByName(mixed $v): bool { return gettype($v) === 'integer'; }
function isNumberByExample(mixed $v): bool { return gettype(3) === gettype($v); }
function isPlain(mixed $v): bool { return \is_scalar($v); }
function isMissing(mixed $v): bool { return $v === null; }
function isPresent(mixed $v): bool { return null !== $v; }

function f(Pen|Ink $a, int|Pen $b, ?Pen $c): void {
    if (isPen($a)) {
        $a1 = $a; } else {
        $a2 = $a; }
    if (isNotPen($a)) {
        $a3 = $a; } else {
        $a4 = $a; }
    if (!isAPen($a)) {
        $a5 = $a; } else {
        $a6 = $a; }
    if (isNumber($b)) {
        $b1 = $b; } else {
        $b2 = $b; }
    if (isNumberByName($b)) {
        $b3 = $b; } else {
        $b4 = $b; }
    if (isNumberByExample($b)) {
        $b5 = $b; } else {
        $b6 = $b; }
    if (isPlain($b)) {
        $b7 = $b; } else {
        $b8 = $b; }
    if (isMissing($c)) {
        $c1 = $c; } else {
        $c2 = $c; }
    if (isPresent($c)) {
        $c3 = $c; } else {
        $c4 = $c; }
    if (!isPen($a)) { return; }
    $a7 = $a;
}
"#,
        &[
            ("$a1", "Pen"),
            ("$a2", "Ink"),
            ("$a3", "Ink"),
            ("$a4", "Pen"),
            ("$a5", "Ink"),
            ("$a6", "Pen"),
            ("$a7", "Pen"),
            ("$b1", "int"),
            ("$b2", "Pen"),
            ("$b3", "int"),
            ("$b4", "Pen"),
            ("$b5", "int"),
            ("$b6", "Pen"),
            ("$b7", "int"),
            ("$b8", "Pen"),
            ("$c1", "null"),
            ("$c2", "Pen"),
            ("$c3", "Pen"),
            ("$c4", "null"),
        ],
    );
}

/// `== null` also holds for `''` and `0`, so it proves only that the value
/// failing it is not `null`.
#[test]
fn a_loose_null_comparison_only_rules_null_out() {
    assert_assigned_types(
        r#"<?php
function isBlank(mixed $v): bool { return $v == null; }
function isFilled(mixed $v): bool { return $v != null; }
function f(?string $a): void {
    if (isBlank($a)) {
        $a1 = $a; } else {
        $a2 = $a; }
    if (isFilled($a)) {
        $a3 = $a; } else {
        $a4 = $a; }
}
"#,
        &[
            ("$a1", "?string"),
            ("$a2", "string"),
            ("$a3", "string"),
            ("$a4", "?string"),
        ],
    );
}

#[test]
fn a_body_that_is_more_than_one_check_narrows_nothing() {
    assert_assigned_types(
        r#"<?php
class Pen {}
function early(mixed $v): bool { if ($v === 1) { return true; } return $v instanceof Pen; }
function either(mixed $v): bool { return $v instanceof Pen || rand(0, 1); }
function other(mixed $v, mixed $w): bool { return $w instanceof Pen; }
function many(mixed ...$v): bool { return is_array($v); }
function f(Pen|int $a, Pen|int $b): void {
    if (early($a)) {
        $a1 = $a; }
    if (either($a)) {
        $a2 = $a; }
    if (other($a, $b)) {
        $a3 = $a;
        $b1 = $b; }
    if (many($a)) {
        $a4 = $a; }
}
"#,
        &[
            ("$a1", "Pen|int"),
            ("$a2", "Pen|int"),
            ("$a3", "Pen|int"),
            ("$b1", "Pen"),
            ("$a4", "Pen|int"),
        ],
    );
}

#[test]
fn methods_narrow_through_every_call_form() {
    assert_assigned_types(
        r#"<?php
class Pen {
    public function same(mixed $v): bool { return $v instanceof self; }
}
class Check {
    public static function isPen(mixed $v): bool { return $v instanceof Pen; }
    public function isInt(mixed $v): bool { return is_int($v); }
    public function own(Pen|int $a): void {
        if ($this->isInt($a)) {
        $a1 = $a; } else {
        $a2 = $a; }
        if (self::isPen($a)) {
        $a3 = $a; }
    }
}
class SubCheck extends Check {}
function f(Pen|int $b, Check $check, SubCheck $sub, Pen $pen): void {
    if (Check::isPen($b)) {
        $b1 = $b; } else {
        $b2 = $b; }
    if ($check->isInt($b)) {
        $b3 = $b; }
    if ($sub->isInt($b)) {
        $b4 = $b; }
    if ($pen->same($b)) {
        $b5 = $b; } else {
        $b6 = $b; }
}
"#,
        &[
            ("$a1", "int"),
            ("$a2", "Pen"),
            ("$a3", "Pen"),
            ("$b1", "Pen"),
            ("$b2", "int"),
            ("$b3", "int"),
            ("$b4", "int"),
            ("$b5", "Pen"),
            ("$b6", "int"),
        ],
    );
}

/// What a body checks holds for that body alone, while a tag is a contract
/// the overriding method keeps.
#[test]
fn an_override_does_not_inherit_the_check_of_the_body_it_replaces() {
    assert_assigned_types(
        r#"<?php
class Pen {}
class Check {
    public function test(mixed $v): bool { return $v instanceof Pen; }
    /** @phpstan-assert-if-true Pen $v */
    public function tagged(mixed $v): bool { return $v instanceof Pen; }
}
class Loose extends Check {
    public function test(mixed $v): bool { return (bool) rand(0, 1); }
    public function tagged(mixed $v): bool { return is_object($v); }
}
function f(Pen|int $a, Loose $loose): void {
    if ($loose->test($a)) {
        $a1 = $a; }
    if ($loose->tagged($a)) {
        $a2 = $a; }
}
"#,
        &[("$a1", "Pen|int"), ("$a2", "Pen")],
    );
}

#[test]
fn closures_narrow_when_held_captured_or_called_on_the_spot() {
    assert_assigned_types(
        r#"<?php
namespace App\Models;
class Pen {}
namespace App;
use App\Models\Pen as Biro;
class Ink {}
function f(Biro|Ink $a): void {
    $isPen = function (mixed $v): bool { return $v instanceof Biro; };
    $isInk = fn (mixed $v): bool => $v instanceof Ink;
    if ($isPen($a)) {
        $a1 = $a; } else {
        $a2 = $a; }
    if ($isInk($a)) {
        $a3 = $a; }
    if ((fn (mixed $v): bool => $v instanceof Ink)($a)) {
        $a4 = $a; } else {
        $a5 = $a; }
    $g = function (Biro|Ink $b) use ($isInk): void {
        if ($isInk($b)) {
        $b1 = $b; }
    };
}
"#,
        &[
            ("$a1", "Pen"),
            ("$a2", "Ink"),
            ("$a3", "Ink"),
            ("$a4", "Ink"),
            ("$a5", "Pen"),
            ("$b1", "Ink"),
        ],
    );
}

/// Closures of one signature read as one type, so only the assignments tell
/// which of them a variable holds.
#[test]
fn a_variable_that_may_hold_another_closure_narrows_nothing() {
    assert_assigned_types(
        r#"<?php
class Pen {}
function f(Pen|int $a, bool $flag): void {
    $check = fn (mixed $v): bool => $v instanceof Pen;
    if ($flag) {
        $check = fn (mixed $v): bool => is_int($v);
    }
    if ($check($a)) {
        $a1 = $a; }
}
function g(Pen|int $a, bool $flag, callable $check): void {
    if ($flag) {
        $check = fn (mixed $v): bool => is_int($v);
    }
    if ($check($a)) {
        $a2 = $a; }
}
"#,
        &[("$a1", "Pen|int"), ("$a2", "Pen|int")],
    );
}

#[test]
fn array_filter_keeps_what_the_callable_it_is_handed_checks_for() {
    assert_assigned_types(
        r#"<?php
class Pen {}
function isPen(mixed $v): bool { return $v instanceof Pen; }
class Check { public function isInt(mixed $v): bool { return is_int($v); } }
/** @param array<int, Pen|int> $all */
function f(array $all, Check $check): void {
    $isPen = fn (mixed $v): bool => $v instanceof Pen;
    $r1 = array_filter($all, isPen(...));
    $r2 = array_filter($all, 'isPen');
    $r3 = array_filter($all, $check->isInt(...));
    $r4 = array_filter($all, $isPen);
}
"#,
        &[
            ("$r1", "array<int, Pen>"),
            ("$r2", "array<int, Pen>"),
            ("$r3", "array<int, int>"),
            ("$r4", "array<int, Pen>"),
        ],
    );
}

/// The class a body names is read where the body was written: the caller
/// has a `Pen` of its own, and the global one is neither.
#[test]
fn a_check_in_another_file_names_the_class_that_file_means() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"Lib\\": "lib/", "App\\": "src/", "": "global/"}}}"#,
        &[
            ("lib/Pen.php", "<?php\nnamespace Lib;\nclass Pen {}\n"),
            ("global/Pen.php", "<?php\nclass Pen {}\n"),
            ("src/Pen.php", "<?php\nnamespace App;\nclass Pen {}\n"),
            (
                "lib/Check.php",
                "<?php\nnamespace Lib;\nclass Check {\n    public static function isPen(mixed $v): bool { return $v instanceof Pen; }\n    public static function isGlobalPen(mixed $v): bool { return $v instanceof \\Pen; }\n}\n",
            ),
        ],
    );
    let messages = slow_diagnostic_messages(
        &backend,
        "file:///caller.php",
        r#"<?php
namespace App;
use Lib\Check;
function f(Pen|\Lib\Pen|\Pen $a): void {
    if (Check::isPen($a)) { $a->lib(); }
}
function g(Pen|\Lib\Pen|\Pen $a): void {
    if (Check::isGlobalPen($a)) { $a->global(); }
}
"#,
        "unknown_member",
    );
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[0].contains("Lib\\Pen"), "{messages:?}");
    assert!(!messages[1].contains("\\Pen"), "{messages:?}");
}

#[test]
fn a_checked_argument_is_accepted_where_the_checked_type_is_required() {
    let backend = create_test_backend();
    let messages = slow_diagnostic_messages(
        &backend,
        "file:///closures.php",
        r#"<?php
class Failure { public function getMessage(): string { return ''; } }
function needsInt(int $i): bool { return $i > 1; }
function load(): int|Failure { return 1; }
function run(): bool {
    $isInteger = function (mixed $i): bool { return gettype($i) === gettype(3); };
    $isFailure = function (mixed $e): bool { return $e instanceof Failure; };
    $result = load();
    if ($isInteger($result)) return needsInt($result);
    $result = load();
    if ($isFailure($result)) {
        $result->getMessage();
        return false;
    }
    needsInt($result);
    return needsInt(load());
}
"#,
        "type_mismatch_argument",
    );
    // Only the unchecked call at the end.
    assert_eq!(messages.len(), 1, "{messages:?}");
}

/// Ruling out one class says nothing about another of the same short name.
#[test]
fn classes_sharing_a_short_name_are_told_apart() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"Lib\\": "lib/", "App\\": "src/"}}}"#,
        &[
            ("lib/Pen.php", "<?php\nnamespace Lib;\nclass Pen {}\n"),
            ("src/Pen.php", "<?php\nnamespace App;\nclass Pen {}\n"),
        ],
    );
    let messages = slow_diagnostic_messages(
        &backend,
        "file:///caller.php",
        r#"<?php
namespace App;
function f(Pen|\Lib\Pen $a): void {
    if ($a instanceof \Lib\Pen) { $a->yes(); } else { $a->no(); }
}
"#,
        "unknown_member",
    );
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(messages[0].contains("Lib\\Pen"), "{messages:?}");
    assert!(messages[1].contains("App\\Pen"), "{messages:?}");
}

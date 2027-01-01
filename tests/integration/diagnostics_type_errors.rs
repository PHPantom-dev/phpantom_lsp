use crate::common::message_text;
use crate::common::{
    collect_diagnostics_with, create_test_backend, create_test_backend_with_full_stubs,
    create_test_backend_with_function_stubs, create_test_backend_with_stubs, messages_with_code,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

// ─── Helpers ────────────────────────────────────────────────────────────────

fn collect(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_argument_type_diagnostics,
    )
}

/// [`collect`] with the `UnitEnum` and `BackedEnum` stubs loaded, for a
/// type such as `enum-string` that is written in terms of them.
fn collect_with_enum_stubs(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend_with_stubs(),
        php,
        Backend::collect_argument_type_diagnostics,
    )
}

fn collect_with_stubs(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend_with_function_stubs(),
        php,
        Backend::collect_argument_type_diagnostics,
    )
}

fn collect_with_full_stubs(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        php,
        Backend::collect_argument_type_diagnostics,
    )
}

/// Collect diagnostics through the full slow-diagnostic pipeline so that
/// the chain resolution cache is active (as it is during real analysis
/// and LSP requests).  Needed for tests that exercise cross-call-site
/// caching behaviour.
fn collect_slow(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_slow_diagnostics,
    )
}

/// [`collect_slow`] with the full PHP stubs, for code that calls into the
/// standard library (`fclose()`, `strlen()`).
fn collect_slow_with_full_stubs(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        php,
        Backend::collect_slow_diagnostics,
    )
}

fn has_type_error(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|d| {
        d.code
            .as_ref()
            .is_some_and(|c| matches!(c, Code::String(s) if s == "type_mismatch_argument"))
    })
}

fn type_error_count(diags: &[Diagnostic]) -> usize {
    diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(s)) if s == "type_mismatch_argument"))
        .count()
}

// ─── Basic: string passed to int parameter ──────────────────────────────────

#[test]
fn brace_offset_access_reads_like_bracket_access() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(string $s): void {
    takes_int($s{0});
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().any(|m| m.contains("got non-empty-string")),
        "Expected `$s{{0}}` to read as a string offset, got: {diags:?}"
    );
}

#[test]
fn flags_string_passed_to_int_param() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    $s = "hello";
    takes_int($s);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for string passed to int, got: {diags:?}"
    );
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter()
            .any(|m| m.contains("int") && m.contains("\"hello\"")),
        "Expected message mentioning int and the actual string literal, got: {msgs:?}"
    );
}

// ─── No `$this` to call through ─────────────────────────────────────────────

/// A call or a property read through `$this` where there is none has no
/// class to look the member up on, so what it passes is not checked against
/// the enclosing class's member, or against what the method around it last
/// assigned to the property: not in a static method, a closure written in
/// one, or a static closure or arrow function.  The same reads without
/// `static` are checked.
#[test]
fn no_diagnostic_for_member_read_through_missing_this() {
    for is_static in [true, false] {
        let modifier = if is_static { "static " } else { "" };
        let php = format!(
            r#"<?php
class Widget {{}}
class SubWidget extends Widget {{}}
function takes_int(int $x): void {{}}
class Factory {{
    public Widget $w;
    public function widget(): Widget {{ return new Widget(); }}
    public {modifier}function build(): void {{
        takes_int($this->widget());
        takes_int($this->w);
        $nested = function () {{ takes_int($this->widget()); }};
    }}
    public function run(): void {{
        $this->w = new SubWidget();
        $f = {modifier}function () {{
            takes_int($this->widget());
            takes_int($this->w);
        }};
        $g = {modifier}fn () => takes_int($this->widget());
    }}
}}
"#
        );
        for (pipeline, diags) in [("argument", collect(&php)), ("slow", collect_slow(&php))] {
            assert_eq!(
                type_error_count(&diags),
                if is_static { 0 } else { 6 },
                "{pipeline} (static: {is_static}): {diags:?}"
            );
        }
    }
}

// ─── PHP juggling: int passed to string is accepted ─────────────────────────

#[test]
fn no_diagnostic_for_int_to_string_juggling() {
    let php = r#"<?php
function takes_string(string $x): void {}

function test(): void {
    $n = 42;
    takes_string($n);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag int passed to string (PHP type juggling), got: {diags:?}"
    );
}

// ─── Basic: null passed to non-nullable parameter ───────────────────────────

#[test]
fn flags_null_passed_to_non_nullable_param() {
    let php = r#"<?php
function takes_string(string $x): void {}

function test(): void {
    takes_string(null);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for null passed to string, got: {diags:?}"
    );
}

// ─── No diagnostic: correct types ──────────────────────────────────────────

#[test]
fn no_diagnostic_for_correct_types() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    $n = 42;
    takes_int($n);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag correct int argument, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_usleep_with_valid_integer_literal() {
    let php = r#"<?php
function test(): void {
    usleep(10_000);
}
"#;
    let diags = collect_with_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag integer literal within stub int range, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_string_to_string() {
    let php = r#"<?php
function takes_string(string $x): void {}

function test(): void {
    $s = "hello";
    takes_string($s);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag correct string argument, got: {diags:?}"
    );
}

// ─── No diagnostic: nullable parameter accepts null ─────────────────────────

#[test]
fn no_diagnostic_for_null_to_nullable() {
    let php = r#"<?php
function takes_nullable(?string $x): void {}

function test(): void {
    takes_nullable(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag null passed to nullable param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_when_docblock_overrides_nullable_native() {
    // A `@param Item[]` docblock overriding a native `?array` still
    // accepts null at runtime, so passing null must not be flagged.
    let php = r#"<?php
class Item {}

class Component {
    /**
     * @param Item[] $items
     */
    public function __construct(?array $items) {}
}

function test(): void {
    new Component(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag null passed to a docblock-overridden nullable param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_when_default_is_null() {
    // A parameter with a literal `null` default accepts null even when
    // the native hint is non-nullable (the pre-8.4 implicit-nullable form).
    let php = r#"<?php
function takes_default_null(string $baseurl = null): void {}

function test(): void {
    takes_default_null(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag null passed to a param with a null default, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_when_docblock_type_and_default_null() {
    // Combines both facets: docblock type plus a `null` default.
    let php = r#"<?php
class Item {}

function takes_items(array $items = null): void {}

function test(): void {
    takes_items(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag null passed to a param with a null default and array hint, got: {diags:?}"
    );
}

// ─── No diagnostic: subclass passed to parent type ──────────────────────────

#[test]
fn no_diagnostic_for_subclass() {
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

function takes_animal(Animal $a): void {}

function test(): void {
    $cat = new Cat();
    takes_animal($cat);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag subclass Cat passed to Animal param, got: {diags:?}"
    );
}

// ─── Argument whose class does not load ─────────────────────────────────────

#[test]
fn no_diagnostic_for_unloadable_class_passed_to_interface() {
    // Nothing is known of the missing class's interfaces, so whether it
    // implements the parameter's cannot be decided.
    let php = r#"<?php
namespace App;

use Vendor\Missing\TestLogger;

interface LoggerInterface {}

class Factory {
    public function addLogger(LoggerInterface $logger): void {}
    public function addNullable(?LoggerInterface $logger): void {}
}

function test(Factory $factory): void {
    $logger = new TestLogger();
    $factory->addLogger($logger);
    $factory->addNullable($logger);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "An unloadable class should leave the subtype check undecided, got: {diags:?}"
    );
}

#[test]
fn flags_unloadable_class_where_it_cannot_fit() {
    // A final class has no subclasses, and an object is never an int, so
    // these stay mismatches however the missing class is declared.
    let php = r#"<?php
namespace App;

use Vendor\Missing\TestLogger;

final class Sealed {}

function takes_sealed(Sealed $s): void {}
function takes_int(int $n): void {}

function test(): void {
    $logger = new TestLogger();
    takes_sealed($logger);
    takes_int($logger);
}
"#;
    let diags = collect(php);
    assert_eq!(
        type_error_count(&diags),
        2,
        "Expected mismatches for the final class and int parameters, got: {diags:?}"
    );
}

// ─── No diagnostic: mixed parameter accepts anything ────────────────────────

#[test]
fn no_diagnostic_for_mixed_param() {
    let php = r#"<?php
function takes_mixed(mixed $x): void {}

function test(): void {
    takes_mixed(42);
    takes_mixed("hello");
    takes_mixed(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag arguments to mixed param, got: {diags:?}"
    );
}

// ─── No diagnostic: untyped parameter ───────────────────────────────────────

#[test]
fn no_diagnostic_for_untyped_param() {
    let php = r#"<?php
function takes_anything($x): void {}

function test(): void {
    takes_anything(42);
    takes_anything("hello");
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag arguments to untyped param, got: {diags:?}"
    );
}

// ─── No diagnostic: argument unpacking ──────────────────────────────────────

#[test]
fn no_diagnostic_for_unpacking() {
    let php = r#"<?php
function takes_ints(int $a, int $b): void {}

function test(): void {
    $args = ["hello", "world"];
    takes_ints(...$args);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag call with argument unpacking, got: {diags:?}"
    );
}

// ─── No diagnostic: unresolvable function ───────────────────────────────────

#[test]
fn no_diagnostic_for_unresolvable_function() {
    let php = r#"<?php
function test(): void {
    unknown_function(42);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag call to unresolvable function, got: {diags:?}"
    );
}

// ─── Flags: array passed to string ──────────────────────────────────────────

#[test]
fn flags_array_passed_to_string() {
    let php = r#"<?php
function takes_string(string $x): void {}

function test(): void {
    $arr = [1, 2, 3];
    takes_string($arr);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for array passed to string, got: {diags:?}"
    );
}

// ─── Flags: bool passed to string ───────────────────────────────────────────

#[test]
fn flags_bool_passed_to_string() {
    let php = r#"<?php declare(strict_types=1);
function takes_string(string $x): void {}

function test(): void {
    $b = true;
    takes_string($b);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for bool passed to string, got: {diags:?}"
    );
}

// ─── No diagnostic: int to float (PHP widening) ────────────────────────────

#[test]
fn no_diagnostic_for_int_to_float() {
    let php = r#"<?php
function takes_float(float $x): void {}

function test(): void {
    $n = 42;
    takes_float($n);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag int passed to float (PHP widening), got: {diags:?}"
    );
}

// ─── No diagnostic: callable param with closure ─────────────────────────────

#[test]
fn no_diagnostic_for_closure_to_callable() {
    let php = r#"<?php
function takes_callable(callable $fn): void {}

function test(): void {
    takes_callable(function() { return 1; });
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag closure passed to callable, got: {diags:?}"
    );
}

// ─── Calling a closure held in a parenthesized variable ─────────────────────

#[test]
fn flags_result_of_parenthesized_closure_variable_call() {
    let php = r#"<?php
class Customer {}
function takes_int(int $x): void {}

function test(): void {
    $factory = function (): Customer { return new Customer(); };
    takes_int(($factory)());
}
"#;
    let diags = collect(php);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("got Customer")),
        "($factory)() should return what $factory() does, got: {diags:?}"
    );
}

// ─── Static call on a union of class-strings ────────────────────────────────

#[test]
fn static_call_on_class_string_union_keeps_magic_method_results() {
    let php = r#"<?php
class Apple {
    public static function make(): Apple { return new Apple(); }
}
class Pear {
    public static function __callStatic(string $name, array $args): Pear { return new Pear(); }
}
function takes_int(int $x): void {}

function test(bool $flag): void {
    $cls = $flag ? Apple::class : Pear::class;
    takes_int($cls::make());
}
"#;
    let diags = collect(php);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("Apple")
                && message_text(&d.message).contains("Pear")),
        "Pear::make() goes through __callStatic, so the call returns Apple|Pear, got: {diags:?}"
    );
}

// ─── No diagnostic: object param with class instance ────────────────────────

#[test]
fn no_diagnostic_for_class_to_object() {
    let php = r#"<?php
class Foo {}

function takes_object(object $x): void {}

function test(): void {
    $f = new Foo();
    takes_object($f);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag class instance passed to object, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_generic_class_to_object() {
    let php = r#"<?php
/** @template T */
class Collection {}

class Foo {}

function takes_object(object $x): void {}

/** @param Collection<Foo> $c */
function test(Collection $c): void {
    takes_object($c);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Type arguments have no say in whether a value is an object, got: {diags:?}"
    );
}

#[test]
fn flags_nullable_class_to_object() {
    let php = r#"<?php
class Foo {}

function takes_object(object $x): void {}

function test(?Foo $f): void {
    takes_object($f);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "`null` is not an object, so a nullable argument does not satisfy `object`"
    );
}

// ─── Flags: wrong class type ────────────────────────────────────────────────

#[test]
fn flags_wrong_class_type() {
    let php = r#"<?php
class Dog {}
class Cat {}

function takes_dog(Dog $d): void {}

function test(): void {
    $cat = new Cat();
    takes_dog($cat);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for Cat passed to Dog param, got: {diags:?}"
    );
}

// ─── No diagnostic: class named `Number` is not the `number` pseudo-type ─────

#[test]
fn no_diagnostic_for_class_named_number() {
    // `number` is a PHPDoc-only pseudo-type, but PHP allows a real class named
    // `Number` (e.g. PHP 8.4's `BcMath\Number`). The class must not be shadowed
    // by the pseudo-type, otherwise a valid argument is wrongly flagged.
    let php = r#"<?php
namespace App;

class Number {
    public function __construct(public string $value) {}
}

function scale(Number $n): void {}

function test(string $v): void {
    scale(new Number($v));
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A `Number` argument passed to a `Number` param must not be flagged, got: {diags:?}"
    );
}

#[test]
fn flags_wrong_type_to_number_class_param() {
    // The `Number` class must still participate in genuine mismatch detection:
    // passing an unrelated class where a `Number` is expected is an error.
    let php = r#"<?php
namespace App;

class Number {}
class Money {}

function scale(Number $n): void {}

function test(): void {
    scale(new Money());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Passing Money to a Number param should be flagged, got: {diags:?}"
    );
}

// ─── No diagnostic: a user class shadows an alias-with-native-counterpart ───

#[test]
fn no_diagnostic_for_class_named_integer_via_phpdoc_param() {
    // `integer` is only a legacy PHP alias for `int`, never a reserved
    // keyword, so a project may declare a real class named `Integer`. A
    // `@param Integer $value` annotation naming that class must resolve to
    // the class, not PHP's `int` alias.
    let php = r#"<?php
final class Integer {}

/** @param Integer $value */
function acceptsInteger($value): void {}

acceptsInteger(new Integer());
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "An `Integer` argument passed to a `@param Integer` param must not be flagged, got: {diags:?}"
    );
}

#[test]
fn flags_wrong_type_to_integer_class_phpdoc_param() {
    // The `Integer` class must still participate in genuine mismatch
    // detection: passing an unrelated class where `Integer` is expected is
    // an error.
    let php = r#"<?php
final class Integer {}
final class Money {}

/** @param Integer $value */
function acceptsInteger($value): void {}

acceptsInteger(new Money());
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Passing Money to an `@param Integer` param should be flagged, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_classes_named_boolean_double_resource_via_phpdoc_param() {
    // `boolean`, `double`, and `resource` share the same status as
    // `integer`: PHP aliases/legacy names with no reserved keyword, so a
    // project may declare classes with these names and they must win over
    // the pseudo-type reading.
    let php = r#"<?php
final class Boolean {}
final class Double {}
final class Resource {}

/**
 * @param Boolean $b
 * @param Double $d
 * @param Resource $r
 */
function accepts($b, $d, $r): void {}

accepts(new Boolean(), new Double(), new Resource());
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Boolean/Double/Resource class instances must not be flagged against \
         same-named @param annotations, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_classes_named_scalar_and_numeric() {
    // `scalar` and `numeric` are PHPDoc-only pseudo-types with no native
    // spelling, so `Scalar` and `Numeric` are ordinary class names —
    // nikic/php-parser ships a `PhpParser\Node\Scalar`. Folding either into
    // the pseudo-type leaves the name unresolvable and every subtype check
    // against it fails.
    let php = r#"<?php
namespace App;

class Expr {}
class Scalar extends Expr {}
class Numeric extends Expr {}

function takesExpr(Expr $e): void {}

/**
 * @param Scalar $s
 * @param Numeric $n
 */
function accepts($s, $n): void {
    takesExpr($s);
    takesExpr($n);
}

function nativeParam(Scalar $s): void {
    takesExpr($s);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A `Scalar`/`Numeric` subclass passed to its parent's param must not be \
         flagged, got: {diags:?}"
    );
}

#[test]
fn flags_wrong_type_to_scalar_class_param() {
    // The `Scalar` class must still participate in genuine mismatch
    // detection rather than being silently unresolvable.
    let php = r#"<?php
namespace App;

class Scalar {}
class Money {}

function takesScalar(Scalar $s): void {}

function test(): void {
    takesScalar(new Money());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Passing Money to a Scalar param should be flagged, got: {diags:?}"
    );
}

#[test]
fn lowercase_scalar_and_numeric_stay_pseudo_types() {
    // The lowercase spellings keep their PHPDoc meaning: `scalar` accepts an
    // `int`, and an object does not satisfy it.
    let php = r#"<?php
namespace App;

class Money {}

/** @param scalar $s */
function takesScalar($s): void {}

function test(): void {
    takesScalar(1);
    takesScalar(new Money());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "An object passed to a `@param scalar` must be flagged, got: {diags:?}"
    );
}

// ─── No diagnostic: interface implementation ────────────────────────────────

#[test]
fn no_diagnostic_for_interface_impl() {
    let php = r#"<?php
interface Printable {
    public function print(): void;
}
class Report implements Printable {
    public function print(): void {}
}

function takes_printable(Printable $p): void {}

function test(): void {
    $r = new Report();
    takes_printable($r);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag interface impl passed to interface param, got: {diags:?}"
    );
}

// ─── Diagnostic has correct code and severity ───────────────────────────────

#[test]
fn diagnostic_has_correct_code_and_severity() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    $s = "hello";
    takes_int($s);
}
"#;
    let diags = collect(php);
    let type_diags: Vec<_> = diags
        .iter()
        .filter(|d| {
            d.code
                .as_ref()
                .is_some_and(|c| matches!(c, Code::String(s) if s == "type_mismatch_argument"))
        })
        .collect();
    assert!(
        !type_diags.is_empty(),
        "Expected at least one type error diagnostic"
    );
    assert_eq!(
        type_diags[0].severity,
        Some(DiagnosticSeverity::Error),
        "Type error should be ERROR severity"
    );
    assert_eq!(
        type_diags[0].source.as_deref(),
        Some("phpantom"),
        "Source should be phpantom"
    );
}

// ─── Method calls: flags wrong type to method parameter ─────────────────────

#[test]
fn flags_wrong_type_to_method_param() {
    let php = r#"<?php
class Formatter {
    public function format(string $text): string {
        return $text;
    }
}

function test(): void {
    $f = new Formatter();
    $arr = [1, 2, 3];
    $f->format($arr);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for array passed to string method param, got: {diags:?}"
    );
}

// ─── Method calls: no diagnostic for correct type ───────────────────────────

#[test]
fn no_diagnostic_for_correct_method_arg() {
    let php = r#"<?php
class Formatter {
    public function format(string $text): string {
        return $text;
    }
}

function test(): void {
    $f = new Formatter();
    $f->format("hello");
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag correct string argument to method, got: {diags:?}"
    );
}

// ─── Static method calls ────────────────────────────────────────────────────

#[test]
fn flags_wrong_type_to_static_method() {
    let php = r#"<?php
class MathHelper {
    public static function add(int $a, int $b): int {
        return $a + $b;
    }
}

function test(): void {
    MathHelper::add("hello", "world");
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type errors for strings passed to int static method params, got: {diags:?}"
    );
}

// ─── Constructor calls ──────────────────────────────────────────────────────

#[test]
fn flags_wrong_type_to_constructor() {
    let php = r#"<?php
class User {
    public function __construct(
        public string $name,
        public int $age,
    ) {}
}

function test(): void {
    new User(42, "not a number");
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type errors for wrong types in constructor, got: {diags:?}"
    );
}

// ─── Multiple arguments: only wrong ones flagged ────────────────────────────

#[test]
fn flags_only_wrong_argument() {
    let php = r#"<?php
function mixed_params(int $a, string $b, float $c): void {}

function test(): void {
    $arr = [1, 2];
    mixed_params(42, $arr, 3.14);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    // Argument 2 ($b) should be flagged: array passed to string
    assert!(
        msgs.iter()
            .any(|m| m.contains("$b") && m.contains("string")),
        "Expected type error for arg 2 ($b), got: {msgs:?}"
    );
}

// ─── Union type: compatible if any branch matches ───────────────────────────

#[test]
fn no_diagnostic_for_matching_union_branch() {
    let php = r#"<?php
function takes_int_or_string(int|string $x): void {}

function test(): void {
    $s = "hello";
    takes_int_or_string($s);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string passed to int|string, got: {diags:?}"
    );
}

// ─── Literal values ─────────────────────────────────────────────────────────

#[test]
fn no_diagnostic_for_literal_int_to_int() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    takes_int(42);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag literal int passed to int, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_literal_string_to_string() {
    let php = r#"<?php
function takes_string(string $x): void {}

function test(): void {
    takes_string("hello");
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag literal string passed to string, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_literal_true_to_bool() {
    let php = r#"<?php
function takes_bool(bool $x): void {}

function test(): void {
    takes_bool(true);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag literal true passed to bool, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_literal_float_to_float() {
    let php = r#"<?php
function takes_float(float $x): void {}

function test(): void {
    takes_float(3.14);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag literal float passed to float, got: {diags:?}"
    );
}

// ─── No diagnostic for self/static parameters ──────────────────────────────

#[test]
fn no_diagnostic_for_self_param() {
    let php = r#"<?php
class Node {
    public function merge(self $other): void {}
}

function test(): void {
    $a = new Node();
    $b = new Node();
    $a->merge($b);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag self parameter (skipped conservatively), got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_self_in_union_param() {
    let php = r#"<?php
class Decimal {
    public function add(int|self|string $value): self { return $this; }
}

function test(): void {
    $a = new Decimal();
    $b = new Decimal();
    $a->add($b);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Decimal passed to int|self|string (self in union), got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_self_param_reached_through_a_property() {
    // The receiver is a property, so the enclosing class (`Machine`) is
    // not the class declaring `canChangeTo` — `self` must bind to `State`.
    let php = r#"<?php
enum State: string
{
    case A = 'a';
    case B = 'b';

    public function canChangeTo(self $newState): bool { return true; }
}

class Machine
{
    public State $state = State::A;

    public function go(): void
    {
        $this->state->canChangeTo(State::B);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag an enum case passed to a self parameter of the same enum, got: {diags:?}"
    );
}

#[test]
fn self_param_mismatch_names_the_declaring_class() {
    let php = r#"<?php
class Node {
    public function merge(self $other): void {}
}
class Other {}
class Machine {
    public Node $node;
    public function go(): void {
        $this->node->merge(new Other());
    }
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(
        msgs,
        vec!["Argument 1 ($other) expects Node, got Other".to_string()],
        "The message must name the class `self` resolves to, not the keyword"
    );
}

#[test]
fn no_diagnostic_for_inherited_self_param_given_the_declaring_class() {
    // `self` in an inherited method binds to the class that declares it,
    // so `Base` is still an acceptable argument when called on a `Child`.
    let php = r#"<?php
class Base {
    public function merge(self $other): void {}
}
class Child extends Base {}
class Machine {
    public Child $child;
    public function go(): void {
        $this->child->merge(new Base());
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Base passed to an inherited self parameter, got: {diags:?}"
    );
}

#[test]
fn parent_param_is_resolved_to_the_parent_class() {
    let php = r#"<?php
class Base {}
class Other {}
class Mid extends Base {
    public function take(parent $p): void {}
}
class Machine {
    public Mid $mid;
    public function go(): void {
        $this->mid->take(new Base());
        $this->mid->take(new Other());
    }
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(
        msgs,
        vec!["Argument 1 ($p) expects Base, got Other".to_string()],
        "`parent` must resolve to Base: accept a Base, reject an unrelated class"
    );
}

#[test]
fn inherited_parent_param_resolves_to_the_declaring_classes_parent() {
    // `parent` in `Mid::take` means `Base`, whatever class the call is made
    // on, so calling it on a `Leaf` must still accept a `Base` and must not
    // silently demand a `Mid`.
    let php = r#"<?php
class Base {}
class Other {}
class Mid extends Base {
    public function take(parent $p): void {}
}
class Leaf extends Mid {}
class Machine {
    public Leaf $leaf;
    public function go(): void {
        $this->leaf->take(new Base());
        $this->leaf->take(new Other());
    }
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(
        msgs,
        vec!["Argument 1 ($p) expects Base, got Other".to_string()],
        "an inherited `parent` must stay bound to Base, not to the owner's parent Mid"
    );
}

#[test]
fn no_diagnostic_for_static_param_with_matching_enum_case() {
    let php = r#"<?php
enum State: string {
    case A = 'a';
    case B = 'b';

    /** @param static $newState */
    public function canChangeTo($newState): bool { return true; }
}
class Machine {
    public State $state = State::A;
    public function go(): void {
        $this->state->canChangeTo(State::B);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag an enum case passed to a `static` parameter, got: {diags:?}"
    );
}

// ─── No diagnostic: iterable param with array ───────────────────────────────

#[test]
fn no_diagnostic_for_array_to_iterable() {
    let php = r#"<?php
function takes_iterable(iterable $items): void {}

function test(): void {
    $arr = [1, 2, 3];
    takes_iterable($arr);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag array passed to iterable, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_traversable_class_to_iterable() {
    let php = r#"<?php
interface Traversable {}
interface Iterator extends Traversable {}

class Bag implements Iterator {}

function takes_iterable(iterable $items): void {}

function test(Bag $bag): void {
    takes_iterable($bag);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "`iterable` is `array|Traversable`, got: {diags:?}"
    );
}

#[test]
fn flags_non_traversable_class_to_iterable() {
    let php = r#"<?php
interface Traversable {}

class Bag {}

function takes_iterable(iterable $items): void {}

function test(Bag $bag): void {
    takes_iterable($bag);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A class with no Traversable in its hierarchy cannot be iterated"
    );
}

// ─── Message format ─────────────────────────────────────────────────────────

#[test]
fn message_mentions_param_name_and_types() {
    let php = r#"<?php
function takes_int(int $count): void {}

function test(): void {
    $s = "hello";
    takes_int($s);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(!msgs.is_empty(), "Expected at least one type error");
    let msg = &msgs[0];
    assert!(
        msg.contains("$count"),
        "Message should mention parameter name, got: {msg}"
    );
    assert!(
        msg.contains("int"),
        "Message should mention expected type, got: {msg}"
    );
    assert!(
        msg.contains("\"hello\""),
        "Message should mention the actual literal type, got: {msg}"
    );
}

// ─── Message shows FQN when short names collide ─────────────────────────────

#[test]
fn message_always_shows_fqn() {
    // Diagnostic messages always show full type names (FQN) so the
    // developer can find and fix the types.  Short names strip the
    // namespace which is the very information needed to resolve a
    // mismatch.
    let php = r#"<?php
namespace Vendor { class Foo {} }
namespace App { class Foo {} }

namespace {
/** @param \Vendor\Foo $f */
function takes_vendor(\Vendor\Foo $f): void {}

function test(): void {
    /** @var \App\Foo $f */
    $f = null;
    takes_vendor($f);
}
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !msgs.is_empty(),
        "Expected a type error for different-FQN same-short-name classes"
    );
    let msg = &msgs[0];
    // The message must include namespace-qualified names so the two
    // types are distinguishable.  Never "expects Foo, got Foo".
    assert!(
        msg.contains("Vendor\\Foo") && msg.contains("App\\Foo"),
        "Message should show FQN when short names collide, got: {msg}"
    );
}

// ─── Built-in function with stubs ───────────────────────────────────────────

#[test]
fn flags_array_passed_to_stub_function() {
    // str_contains expects (string $haystack, string $needle)
    let php = r#"<?php
function test(): void {
    $arr = [1, 2, 3];
    str_contains($arr, "x");
}
"#;
    let diags = collect_with_stubs(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for array passed to str_contains, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_correct_stub_function() {
    let php = r#"<?php
function test(): void {
    str_contains("hello world", "hello");
}
"#;
    let diags = collect_with_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag correct string args to str_contains, got: {diags:?}"
    );
}

// ─── No diagnostic: nullable arg to nullable param ──────────────────────────

#[test]
fn no_diagnostic_for_nullable_to_nullable() {
    let php = r#"<?php
function takes_nullable(?int $x): void {}

function test(?int $val): void {
    takes_nullable($val);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag ?int passed to ?int, got: {diags:?}"
    );
}

// ─── No diagnostic: default value param when argument omitted ───────────────

#[test]
fn no_false_positive_for_default_params() {
    let php = r#"<?php
function with_defaults(int $a, string $b = "hello"): void {}

function test(): void {
    with_defaults(42);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag when fewer args than params (defaults cover), got: {diags:?}"
    );
}

// ─── Multiple calls in same function ────────────────────────────────────────

#[test]
fn flags_multiple_bad_calls() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    $s = "hello";
    takes_int($s);
    $arr = [1, 2];
    takes_int($arr);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.len() >= 2,
        "Expected at least 2 type errors, got {}: {msgs:?}",
        msgs.len()
    );
}

// ─── No diagnostic for array to array param ─────────────────────────────────

#[test]
fn no_diagnostic_for_array_to_array() {
    let php = r#"<?php
function takes_array(array $items): void {}

function test(): void {
    $arr = [1, 2, 3];
    takes_array($arr);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag array passed to array, got: {diags:?}"
    );
}

// ─── Flags: string literal passed to int param ─────────────────────────────

#[test]
fn flags_string_literal_to_int() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    takes_int("hello");
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for string literal to int, got: {diags:?}"
    );
}

// ─── Flags: null literal to non-nullable ────────────────────────────────────

#[test]
fn flags_null_literal_to_non_nullable() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    takes_int(null);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for null to int, got: {diags:?}"
    );
}

// ─── Nested calls ───────────────────────────────────────────────────────────

#[test]
fn no_diagnostic_in_nested_scope() {
    let php = r#"<?php
function takes_int(int $x): void {}

class Foo {
    public function bar(): void {
        $n = 42;
        takes_int($n);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag correct call inside method, got: {diags:?}"
    );
}

#[test]
fn flags_error_in_nested_scope() {
    let php = r#"<?php
function takes_int(int $x): void {}

class Foo {
    public function bar(): void {
        $s = "hello";
        takes_int($s);
    }
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error inside method body, got: {diags:?}"
    );
}

// ─── No diagnostic for bool to bool ─────────────────────────────────────────

#[test]
fn no_diagnostic_for_bool_to_bool() {
    let php = r#"<?php
function takes_bool(bool $x): void {}

function test(): void {
    $b = false;
    takes_bool($b);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag bool passed to bool, got: {diags:?}"
    );
}

// ─── No diagnostic for null to nullable union ───────────────────────────────

#[test]
fn no_diagnostic_for_null_to_nullable_union() {
    let php = r#"<?php
function takes_nullable_union(string|null $x): void {}

function test(): void {
    takes_nullable_union(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag null to string|null, got: {diags:?}"
    );
}

// ─── No diagnostic for new expression to matching class param ───────────────

#[test]
fn no_diagnostic_for_new_to_class_param() {
    let php = r#"<?php
class User {}

function takes_user(User $u): void {}

function test(): void {
    takes_user(new User());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag new User() passed to User param, got: {diags:?}"
    );
}

// ─── Flags: incompatible new expression ─────────────────────────────────────

#[test]
fn flags_new_wrong_class() {
    let php = r#"<?php
class Dog {}
class Cat {}

function takes_dog(Dog $d): void {}

function test(): void {
    takes_dog(new Cat());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for new Cat() passed to Dog param, got: {diags:?}"
    );
}

// ─── Numeric string literals vs numeric-string ──────────────────────────────

/// Every value in `[1, 1.5, '123']` is numeric, so a read off the array is
/// numeric whichever entry the key lands on. Widening the members to
/// `int|float|string` at construction loses that: a bare `string` cannot be
/// proven numeric, and a value that is numeric on every branch gets reported.
#[test]
fn no_diagnostic_for_a_dynamic_key_read_off_an_all_numeric_literal_array() {
    let php = r#"<?php
/** @param numeric $v */
function takes_numeric($v): void {}

function test(): void {
    $values = [1, 1.5, '123'];
    $key = array_rand($values);
    takes_numeric($values[$key]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Every entry of the literal array is numeric, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join("; ")
    );
}

/// The literal-key counterpart of the case above: the entry addressed by
/// `[2]` is the exact value written at that position.
#[test]
fn no_diagnostic_for_a_literal_key_read_off_an_all_numeric_literal_array() {
    let php = r#"<?php
/** @param numeric $v */
function takes_numeric($v): void {}

function test(): void {
    $values = [1, 1.5, '123'];
    takes_numeric($values[2]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "The entry at index 2 is the numeric string '123', got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join("; ")
    );
}

/// A value written after construction says the array is being built up, so
/// the entries it can hold are no longer just the ones spelled out.
#[test]
fn a_push_after_construction_widens_the_stored_literal_values() {
    let php = r#"<?php
/** @param numeric $v */
function takes_numeric($v): void {}

function test(string $extra): void {
    $values = [1, 1.5, '123'];
    $values[] = $extra;
    $key = array_rand($values);
    takes_numeric($values[$key]);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "The pushed string is not provably numeric, got no diagnostic"
    );
}

/// A dynamic key over a string-keyed literal reads the union of the values
/// written against those keys, not the base types they belong to.
#[test]
fn no_diagnostic_for_a_dynamic_key_read_off_a_string_keyed_numeric_literal_array() {
    let php = r#"<?php
/** @param numeric $v */
function takes_numeric($v): void {}

function test(string $k): void {
    $values = ['a' => 1, 'b' => 1.5, 'c' => '123'];
    takes_numeric($values[$k]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Every value written into the shape is numeric, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join("; ")
    );
}

/// A constant table is as readable through a dynamic key as a local literal
/// is: the entries it names are fixed at the point it is declared.
#[test]
fn no_diagnostic_for_a_dynamic_key_read_off_a_numeric_constant_table() {
    let php = r#"<?php
/** @param numeric $v */
function takes_numeric($v): void {}

class Ids {
    const TABLE = [1, 1.5, '123'];
}

function test(string $k): void {
    takes_numeric(Ids::TABLE[$k]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Every entry of the constant table is numeric, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join("; ")
    );
}

/// A `use const` import belongs to the `namespace` block that declares it,
/// so the same bare name in another block still reads the global constant.
#[test]
fn constant_import_stays_in_its_namespace_block() {
    let php = r#"<?php
namespace Lib {
    const LIMIT = 10;
}
namespace {
    const LIMIT = [];
    function takes_array(array $a): void {}
}
namespace A {
    use const Lib\LIMIT;
    \takes_array(LIMIT);
}
namespace B {
    \takes_array(LIMIT);
}
"#;
    let diags = collect(php);
    let lines: Vec<u32> = diags
        .iter()
        .filter(|d| {
            d.code
                .as_ref()
                .is_some_and(|c| matches!(c, Code::String(s) if s == "type_mismatch_argument"))
        })
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(
        lines,
        vec![10],
        "Only block A's `LIMIT` is the imported int, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join("; ")
    );
}

/// A read that lands on a value the target cannot hold still reports, and
/// names the specific value that fails rather than its base type.
#[test]
fn a_dynamic_key_read_reports_the_literal_value_that_fails() {
    // Under strict_types=1 neither the float nor the numeric-string
    // literal coerce into `int`, so the union still has a genuine
    // mismatch to report (outside strict_types, PHP's weak-typing
    // coercion makes all three literals valid `int` arguments).
    let php = r#"<?php
declare(strict_types=1);

function takesInt(int $x): void {}

function test(): void {
    $values = [1, 1.5, '123'];
    $key = array_rand($values);
    takesInt($values[$key]);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("1|1.5|'123'"), "{messages:?}");
}

#[test]
fn no_diagnostic_for_numeric_string_literal_to_numeric_string() {
    let php = r#"<?php
/** @param numeric-string $v */
function takes_numeric_string(string $v): void {}

function test(): void {
    takes_numeric_string('0.00');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag numeric string literal '0.00' passed to numeric-string param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_integer_string_literal_to_numeric_string() {
    let php = r#"<?php
/** @param numeric-string $v */
function takes_numeric_string(string $v): void {}

function test(): void {
    takes_numeric_string('42');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag numeric string literal '42' passed to numeric-string param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_numeric_literal_to_union_with_numeric_string() {
    let php = r#"<?php
class Decimal {
    /** @param Decimal|int|numeric-string $value */
    public function add(int|self|string $value): self { return $this; }
}

function test(): void {
    $d = new Decimal();
    $d->add('0.00');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag '0.00' passed to Decimal|int|numeric-string union, got: {diags:?}"
    );
}

#[test]
fn flags_non_numeric_string_literal_to_numeric_string() {
    // String literals are now narrowed to their literal type in argument
    // diagnostics, so we CAN prove `'hello'` is not a numeric-string.
    let php = r#"<?php
/** @param numeric-string $v */
function takes_numeric_string(string $v): void {}

function test(): void {
    takes_numeric_string('hello');
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag non-numeric string literal 'hello' passed to numeric-string param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_non_falsy_string_to_non_empty_string() {
    // `non-falsy-string` (and its Psalm synonym `truthy-string`) excludes
    // both `""` and `"0"`, so it is strictly narrower than
    // `non-empty-string`, which excludes only `""`. Passing one where the
    // other is expected is sound.
    let php = r#"<?php
/** @param non-empty-string $value */
function takes_non_empty_string(string $value): void {}

/** @param non-falsy-string $v */
function probe(string $v): void {
    takes_non_empty_string($v);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag non-falsy-string passed to non-empty-string param, got: {diags:?}"
    );
}

#[test]
fn array_map_callback_param_is_narrowed_by_the_array() {
    let php = r#"<?php
/** @param non-empty-string $s */
function nes(string $s): void {}

/** @param list<non-empty-string> $classes */
function narrowed(array $classes): void {
    array_map(static fn (string $c) => nes($c), $classes);
}
"#;
    let diags = collect_with_stubs(php);
    assert!(
        !has_type_error(&diags),
        "A callback parameter should take the array's element type, got: {diags:?}"
    );

    let php = r#"<?php
/** @param non-empty-string $s */
function nes(string $s): void {}

/** @param list<string> $classes */
function wide(array $classes): void {
    array_map(static fn (string $c) => nes($c), $classes);
}
"#;
    let diags = collect_with_stubs(php);
    assert!(
        has_type_error(&diags),
        "A plain string element should still be flagged, got: {diags:?}"
    );
}

#[test]
fn concatenating_a_non_empty_operand_is_non_empty() {
    let php = r#"<?php
/** @param non-empty-string $s */
function nes(string $s): void {}

/** @param non-falsy-string $s */
function nfs(string $s): void {}

/** @param non-empty-string $ne */
function probe(string $u, string $ne, int $id): void {
    nes('x' . $u);
    nes($u . '/');
    nfs('https://' . $u . '/product/' . $id);
    nfs($ne . $ne);
    nes($id . $u);
    nfs($ne . '0');
    $path = '/';
    $path .= $u;
    nes($path);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Concatenations with a non-empty operand should be non-empty, got: {diags:?}"
    );
}

#[test]
fn concatenating_possibly_empty_operands_is_not_non_empty() {
    let php = r#"<?php
/** @param non-empty-string $s */
function nes(string $s): void {}

/** @param non-falsy-string $s */
function nfs(string $s): void {}

/** @param non-empty-string $ne */
function probe(string $u, ?string $v, string $ne): void {
    nes($u . $v);
    nfs($ne . $u);
    nfs('0' . $u);
}
"#;
    let diags = collect(php);
    let type_errors = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "type_mismatch_argument"))
        .count();
    assert_eq!(type_errors, 3, "got: {diags:?}");
}

#[test]
fn no_diagnostic_for_truthy_string_to_non_empty_string() {
    let php = r#"<?php
/** @param non-empty-string $value */
function takes_non_empty_string(string $value): void {}

/** @param truthy-string $v */
function probe(string $v): void {
    takes_non_empty_string($v);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag truthy-string passed to non-empty-string param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_truthy_string_to_non_falsy_string() {
    // truthy-string and non-falsy-string are synonyms.
    let php = r#"<?php
/** @param non-falsy-string $value */
function takes_non_falsy_string(string $value): void {}

/** @param truthy-string $v */
function probe(string $v): void {
    takes_non_falsy_string($v);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag truthy-string passed to non-falsy-string param, got: {diags:?}"
    );
}

/// The `non-empty-…` refinements are all inhabited by the literal `"0"`,
/// which is falsy, so each one stops at `non-empty-string` and none of them
/// satisfies `non-falsy-string`.
#[test]
fn flags_non_empty_refinements_passed_to_non_falsy_string() {
    for refinement in [
        "non-empty-string",
        "non-empty-literal-string",
        "non-empty-lowercase-string",
        "non-empty-uppercase-string",
    ] {
        let php = format!(
            r#"<?php
/** @param non-falsy-string $value */
function takes_non_falsy_string(string $value): void {{}}

/** @param non-empty-string $lenient */
function takes_non_empty_string(string $lenient): void {{}}

/** @param {refinement} $v */
function probe(string $v): void {{
    takes_non_empty_string($v);
}}
"#
        );
        let diags = collect(&php);
        assert!(
            !has_type_error(&diags),
            "{refinement} is a non-empty-string, got: {diags:?}"
        );

        let php = php.replace("takes_non_empty_string($v);", "takes_non_falsy_string($v);");
        let diags = collect(&php);
        assert!(
            has_type_error(&diags),
            "{refinement} admits \"0\", so it is not a non-falsy-string, got: {diags:?}"
        );
    }
}

/// A refinement of a scalar is a subtype of the scalar, so the base type
/// handed to it is reported: a plain `string` may be `''`, an `int` may be
/// `0`, a `bool` may be the other boolean. PHPStan reports each of these as
/// `argument.type`, and Psalm as `ArgumentTypeCoercion`.
#[test]
fn base_scalar_passed_to_a_refinement_of_it_is_reported() {
    for (base, refinement) in [
        ("string", "non-empty-string"),
        ("string", "numeric-string"),
        ("string", "literal-string"),
        ("string", "non-empty-literal-string"),
        ("string", "lowercase-string"),
        ("string", "non-empty-lowercase-string"),
        ("string", "uppercase-string"),
        ("string", "non-empty-uppercase-string"),
        ("string", "truthy-string"),
        ("string", "non-falsy-string"),
        ("string", "callable-string"),
        ("string", "trait-string"),
        ("string", "enum-string"),
        ("int", "positive-int"),
        ("int", "non-negative-int"),
        ("int", "int<1, 100>"),
        ("bool", "true"),
        ("bool", "false"),
    ] {
        let php = format!(
            r#"<?php
/** @param {refinement} $value */
function takes({base} $value): void {{}}

function probe({base} $v): void {{
    takes($v);
}}
"#
        );
        let diags = collect_with_enum_stubs(&php);
        assert!(
            has_type_error(&diags),
            "a bare {base} is not known to be a {refinement}, got: {diags:?}"
        );
    }
}

#[test]
fn bcmath_results_are_numeric_strings() {
    let php = r#"<?php
/** @param numeric-string $value */
function takes(string $value): void {}

function probe(\BcMath\Number $number, string $plain): void {
    takes(bcadd('1', '2', 0));
    takes(bcmul('1', '2'));
    takes((string) $number);
    takes($plain);
}
"#;
    let diags = collect_with_full_stubs(php);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        ["Argument 1 ($value) expects numeric-string, got string"],
        "only the plain string should be flagged, got: {diags:?}"
    );
}

#[test]
fn phpunit_assert_not_empty_refines_a_string() {
    let php = r#"<?php
namespace PHPUnit\Framework {
    abstract class Assert {
        final public static function assertNotEmpty(mixed $actual, string $message = ''): void {}
        final public static function assertEmpty(mixed $actual, string $message = ''): void {}
    }
    abstract class TestCase extends Assert {}
}

namespace App {
    /** @param non-empty-string $value */
    function takes(string $value): void {}

    final class PrefixTest extends \PHPUnit\Framework\TestCase {
        public function testPrefix(string $prefix, ?string $other): void {
            self::assertNotEmpty($prefix);
            takes($prefix);
            $this->assertNotEmpty($other);
            takes($other);
        }

        public function testUnchecked(string $prefix): void {
            takes($prefix);
        }
    }
}
"#;
    let diags = collect(php);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(
        lines,
        [22],
        "only the unchecked string should be flagged, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_numeric_string_literal_to_numeric_string_precise() {
    // A numeric string literal like '42' IS a valid numeric-string.
    let php = r#"<?php
/** @param numeric-string $v */
function takes_numeric_string(string $v): void {}

function test(): void {
    takes_numeric_string('42');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag numeric string literal '42' passed to numeric-string param, got: {diags:?}"
    );
}

// ─── Array shape vs generic array ───────────────────────────────────────────

#[test]
fn no_diagnostic_for_array_shape_to_generic_array_string_mixed() {
    let php = r#"<?php
function takes_data(array $data): void {}

/** @param array<string, mixed> $data */
function takes_typed_data(array $data): void {}

function test(): void {
    takes_typed_data(['id' => 1, 'refunded_amount' => 'foo']);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag array shape passed to array<string, mixed> param, got: {diags:?}"
    );
}

// ─── Object shape vs concrete class / object literal ────────────────────────

#[test]
fn no_diagnostic_for_class_satisfying_object_shape() {
    let php = r#"<?php
final class Reading {
    public int $foo = 1;
}

/** @param object{foo: int} $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape(new Reading());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag a class with a matching public property against an object shape, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_object_literal_satisfying_object_shape() {
    let php = r#"<?php
/** @param object{foo: int} $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape((object) ['foo' => 1]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag an anonymous object literal with a matching field against an object shape, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_object_literal_satisfying_object_shape_intersected_with_stdclass() {
    let php = r#"<?php
/** @param object{foo: int}&\stdClass $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape((object) ['foo' => 1]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A non-empty array cast to object is a stdClass with those keys, so it should satisfy object{{foo: int}}&stdClass, got: {diags:?}"
    );
}

#[test]
fn diagnostic_for_class_with_mistyped_property_against_object_shape() {
    let php = r#"<?php
final class Mistyped {
    public string $foo = 'one';
}

/** @param object{foo: int} $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape(new Mistyped());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag a class whose property type doesn't match the object shape, got: {diags:?}"
    );
}

/// A property is read back as stored, so PHP's int-to-string coercion of
/// arguments does not make an `int` property fit a `string` shape entry.
#[test]
fn diagnostic_for_class_with_coercible_property_against_object_shape() {
    let php = r#"<?php
final class IntNative { public int $id = 1; }

/** @property int $id */
final class IntMagic { public function __get(string $n): mixed { return 1; } }

/** @param object{id: string} $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape(new IntNative());
    takesObjectShape(new IntMagic());
}
"#;
    let diags = collect(php);
    assert_eq!(
        type_error_count(&diags),
        2,
        "Should flag both an `int` native and an `int` @property against object{{id: string}}, got: {diags:?}"
    );
}

#[test]
fn diagnostic_for_class_with_static_property_against_object_shape() {
    let php = r#"<?php
final class StaticId { public static string $id = ''; }

/** @param object{id: string} $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape(new StaticId());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A static property is not an instance property, so it should not satisfy the shape, got: {diags:?}"
    );
}

#[test]
fn diagnostic_for_class_missing_property_against_object_shape() {
    let php = r#"<?php
final class Unrelated {
    public int $bar = 1;
}

/** @param object{foo: int} $shape */
function takesObjectShape(object $shape): void {}

function test(): void {
    takesObjectShape(new Unrelated());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag a class that has no property matching the object shape, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// New rules: bare array ↔ typed array
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_bare_array_to_typed_array_generic() {
    let php = r#"<?php
/** @param array<string> $items */
function takes_string_array(array $items): void {}

function test(): void {
    $arr = [];
    takes_string_array($arr);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag bare array passed to array<string>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_bare_array_to_list_generic() {
    let php = r#"<?php
/** @param list<int> $ids */
function takes_ids(array $ids): void {}

function test(): void {
    $arr = [];
    takes_ids($arr);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag bare array passed to list<int>, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Nullable arg → non-nullable param: reported, in either spelling
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn nullable_arg_to_non_nullable_param_is_reported() {
    let php = r#"<?php
class Carbon {}

function takes_carbon(Carbon $c): void {}

function test(?Carbon $c): void {
    takes_carbon($c);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("?Carbon"),
        "the message should name the type passed, got {messages:?}"
    );
}

#[test]
fn nullable_string_to_string_is_reported() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(?string $s): void {
    takes_string($s);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// The same call written with the union spelling of the same type, which
/// used to be the only one of the two that was reported: which spelling a
/// value carries is an accident of how it was produced, so both have to
/// reach the same verdict.
#[test]
fn a_union_spelled_nullable_argument_reads_the_same_as_the_short_one() {
    let php = r#"<?php
function takes_string(string $s): void {}

/** @param string|null $s */
function test($s): void {
    takes_string($s);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// A guard the walker can follow leaves nothing to report, in either
/// spelling — the check is reading the flow rather than reporting every
/// nullable argument on sight.
#[test]
fn a_guarded_nullable_argument_is_not_reported() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(?string $s): void {
    if ($s === null) {
        return;
    }
    takes_string($s);
}

/** @param string|null $s */
function testUnion($s): void {
    if (!$s) {
        return;
    }
    takes_string($s);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A nullable argument whose parameter admits null as one of its union
/// members is fine, and was reported before `?T` was decomposed into the
/// union it stands for: the whole `?Color` matched no single member of
/// `Htmlable|BackedEnum|string|null`, while its halves match one each.
#[test]
fn a_nullable_argument_satisfies_a_union_parameter_that_admits_null() {
    let php = r#"<?php
interface Htmlable {}
enum Color: string { case Red = 'red'; }

function render(Htmlable|BackedEnum|string|null $value): void {}

function test(?Color $color): void {
    render($color);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ═══════════════════════════════════════════════════════════════════════════
// A `void` call hands back no value, so passing it on is reported
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn a_void_call_passed_as_an_argument_is_reported() {
    let php = r#"<?php
function log_it(string $message): void {}
function takes_string(string $s): void {}

function test(): void {
    takes_string(log_it("hi"));
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("void") && messages[0].contains("returns nothing"),
        "the message should say the expression yields nothing, got {messages:?}"
    );
}

#[test]
fn a_void_method_call_passed_as_an_argument_is_reported() {
    let php = r#"<?php
class Logger {
    /** @return void */
    public function write(string $message) {}
}

function takes_string(string $s): void {}

function test(Logger $logger): void {
    takes_string($logger->write("hi"));
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// A `void` argument is wrong whatever the parameter accepts: PHP 8 passes
/// the `null` it substitutes, so a nullable parameter hides the mistake
/// rather than excusing it.
#[test]
fn a_void_call_is_reported_against_a_nullable_parameter() {
    let php = r#"<?php
function log_it(): void {}
function takes_nullable(?string $s): void {}

function test(): void {
    takes_nullable(log_it());
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// `never` is not `void`: a call that never returns hands the parameter no
/// value because the program does not get that far, which is sound for any
/// parameter type.
#[test]
fn a_never_returning_call_passed_as_an_argument_is_not_reported() {
    let php = r#"<?php
function fail(string $message): never { throw new RuntimeException($message); }
function takes_string(string $s): void {}

function test(): void {
    takes_string(fail("boom"));
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A guard ending in a `never` call narrows what follows it wherever the
/// call's receiver comes from: a variable holding the class name, or the
/// `$this` a closure is bound to, inside a class or at the top level the
/// way a Pest test closure is.
#[test]
fn a_never_call_through_a_class_value_or_a_bound_this_ends_the_branch() {
    let php = r#"<?php
class Foo {}
class Aborter {
    public static function fail(): never { throw new \Exception(); }
    public function stop(): never { throw new \Exception(); }
}
class Runner {
    /** @param-closure-this Aborter $callback */
    public static function with(\Closure $callback): void {}
}
/** @param-closure-this Aborter $closure */
function test(string $description, \Closure $closure): void {}
function maybe_foo(): ?Foo { return null; }
function takes_foo(Foo $foo): void {}

function via_class_string(?Foo $x): void {
    $class = Aborter::class;
    if ($x === null) {
        $class::fail();
    }
    takes_foo($x);
}

class Outer {
    public function viaBoundThis(?Foo $x): void {
        Runner::with(function () use ($x) {
            if ($x === null) {
                $this->stop();
            }
            takes_foo($x);
        });
    }
}

test('a top-level closure', function () {
    $x = maybe_foo();
    if ($x === null) {
        $this->stop();
    }
    takes_foo($x);
});
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Nothing produces a value of type `void`, so a parameter annotated with
/// it is the annotation being wrong, not the argument.
#[test]
fn a_void_parameter_annotation_does_not_report_its_arguments() {
    let php = r#"<?php
/** @param void $x */
function takes_void($x): void {}

function test(): void {
    takes_void("hi");
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

#[test]
fn no_diagnostic_for_non_nullable_to_nullable_param() {
    let php = r#"<?php
class Carbon {}

function takes_nullable(?Carbon $c): void {}

function test(): void {
    $c = new Carbon();
    takes_nullable($c);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Carbon passed to ?Carbon, got: {diags:?}"
    );
}

#[test]
fn flags_nullable_string_to_int() {
    // ?string should NOT be accepted where int is expected —
    // the non-null part (string) is still incompatible with int.
    let php = r#"<?php
function takes_int(int $x): void {}

function test(?string $s): void {
    takes_int($s);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type error for ?string passed to int, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// New rules: Stringable objects accepted as string
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_object_to_string() {
    let php = r#"<?php
class HtmlString {
    public function __toString(): string { return ''; }
}

function takes_string(string $s): void {}

function test(): void {
    $h = new HtmlString();
    takes_string($h);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Stringable object passed to string, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_static_return_stringable_to_string() {
    let php = r#"<?php
class Node implements Stringable {
    public function __get($name): static {
        return $this;
    }
    public function __toString(): string { return ''; }
}

function test(): void {
    $n = new Node();
    throw new \Exception($n->Body);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag static(Stringable) object passed to string, got: {diags:?}"
    );
}

#[test]
fn type_error_for_stringable_to_string_under_strict_types() {
    let php = r#"<?php
declare(strict_types=1);

class Name {
    public function __toString(): string { return 'x'; }
}

function takes_string(string $value): void {}

function test(Name $name): void {
    takes_string($name);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type error for Stringable object passed to string under strict_types=1, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_implicit_stringable_to_stringable_param() {
    let php = r#"<?php
declare(strict_types=1);

namespace App;

use Stringable;

final class Direct {
    public function __toString(): string { return 'x'; }
}

class Child extends Direct {}

trait ToStr {
    public function __toString(): string { return 'x'; }
}

class ViaTrait { use ToStr; }

interface Named {
    public function __toString(): string;
}

function takes_union(string|Stringable $thing): void {}
function takes_stringable(Stringable $thing): void {}

function test(Named $named): void {
    takes_union(new Direct());
    takes_stringable(new Direct());
    takes_stringable(new ViaTrait());
    takes_stringable($named);
    takes_stringable(new class { public function __toString(): string { return ''; } });
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Classes declaring __toString() are implicitly Stringable, got: {diags:?}"
    );
}

#[test]
fn key_write_keeps_open_key_domain_of_value_only_array() {
    // `string[]` names no key type, so a string-keyed write leaves the keys
    // as open as they were rather than pinning them to `int|string`.
    let php = r#"<?php
/** @param array<string, string|int> $arguments */
function exec_map(array $arguments): void {}

/** @param array<int, string> $arguments */
function exec_ints(array $arguments): void {}

/**
 * @param string[] $open
 * @param array<int, string> $ints
 */
function test(array $open, array $ints): void {
    $open['--admin'] = 1;
    exec_map($open);
    $ints['x'] = 'y';
    exec_ints($ints);
}
"#;
    let diags = collect(php);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        ["Argument 1 ($arguments) expects array<int, string>, got array{x: 'y', ...<int, string>}"],
        "only the write that widens a declared key domain should be reported"
    );
}

#[test]
fn unloadable_fully_qualified_class_is_printed_without_leading_backslash() {
    let php = r#"<?php
namespace N {
    final class H {}
    final class Ops {
        /** @param array<string, H> $a */
        public static function f(array $a): void {}
    }
    function local(): void {
        Ops::f(['a' => new Missing()]);
    }
}
namespace {
    function g(bool $c): void {
        $o = $c ? new \N\H() : new \Missing\B();
        \N\Ops::f(['a' => $o]);
    }
}
"#;
    let diags = collect(php);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        [
            "Argument 1 ($a) expects array<string, N\\H>, got array{a: N\\Missing}",
            "Argument 1 ($a) expects array<string, N\\H>, got array{a: N\\H|Missing\\B}",
        ],
    );
}

#[test]
fn type_error_for_class_without_to_string_to_stringable_param() {
    let php = r#"<?php
class Plain {}

function takes_stringable(Stringable $thing): void {}

function test(): void {
    takes_stringable(new Plain());
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "Expected type error for a class without __toString() passed to Stringable, got: {diags:?}"
    );
}

/// `Closure` is final and has no `__toString()`, so a closure never fits a
/// `string` parameter, whether native, documented, or part of a union.
#[test]
fn type_error_for_closure_passed_to_string_param() {
    let php = r#"<?php
/** @param string $m */
function documented($m): void {}
function native(string $m): void {}
function union(string|int $m): void {}

function test(): void {
    documented(fn() => 1);
    native(function () { return 1; });
    union(fn() => 1);
}
"#;
    let diags = collect_with_full_stubs(php);
    let messages: Vec<&str> = diags.iter().map(|d| message_text(&d.message)).collect();
    assert_eq!(
        messages,
        [
            "Argument 1 ($m) expects string, got Closure(): 1",
            "Argument 1 ($m) expects string, got Closure(): 1",
            "Argument 1 ($m) expects string|int, got Closure(): 1",
        ],
    );
}

/// `array_reduce()`'s `TCarry` is bound by the initial value and by what
/// the callback returns, so a `true` seed does not make the callback's own
/// `bool` return too wide for the callable it is checked against.
#[test]
fn no_type_error_for_callback_returning_the_base_of_a_literal_seed() {
    let php = r#"<?php
function test(array $items): void {
    array_reduce($items, fn ($carry, $item) => $carry && $item > 0, true);
    array_reduce($items, function ($carry, $item) { return $carry || $item; }, false);
    array_reduce($items, fn ($carry, $item) => $carry . $item, '');
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "the callback's return joins the seed's binding, got: {diags:?}"
    );

    // The callback still has to accept the seed it is handed first.
    let php = r#"<?php
function test(array $items): void {
    array_reduce([1, 2, 3], function (string $foo, int $current): string { return $foo . $current; }, null);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "an `int` seed does not fit a `string` carry, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// New rules: PHP type juggling
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_int_to_string_method() {
    let php = r#"<?php
class Logger {
    public function log(string $message): void {}
}

function test(): void {
    $l = new Logger();
    $l->log(42);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag int passed to string method param (PHP juggling), got: {diags:?}"
    );
}

#[test]
fn still_flags_array_to_string() {
    // array → string is NOT type juggling, it's a real error.
    let php = r#"<?php
function takes_string(string $x): void {}

function test(): void {
    $arr = [1, 2, 3];
    takes_string($arr);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type error for array passed to string, got: {diags:?}"
    );
}

#[test]
fn still_flags_bool_to_int() {
    let php = r#"<?php declare(strict_types=1);
function takes_int(int $x): void {}

function test(): void {
    $b = true;
    takes_int($b);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type error for bool passed to int, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// New rules: list<X> ↔ array<int, X>
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_list_to_array_int() {
    let php = r#"<?php
/** @param array<int, string> $items */
function takes_indexed(array $items): void {}

/** @return list<string> */
function get_list(): array { return []; }

function test(): void {
    takes_indexed(get_list());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag list<string> passed to array<int, string>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_list_of_shapes_to_array_int_of_generic_arrays() {
    let php = r#"<?php
/** @param array<int, array<string, mixed>> $rows */
function takes_rows(array $rows): void {}

function test(): void {
    $rows = [];
    $rows[] = ['item' => 'a', 'qty' => 1];
    takes_rows($rows);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag a list of array shapes passed to \
         array<int, array<string, mixed>>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_array_int_to_list() {
    let php = r#"<?php
/** @param list<string> $items */
function takes_list(array $items): void {}

/** @return array<int, string> */
function get_array(): array { return []; }

function test(): void {
    takes_list(get_array());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag array<int, string> passed to list<string>, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// New rules: class-string covariance
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_class_string_covariance() {
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

/** @param class-string<Animal> $cls */
function takes_animal_class(string $cls): void {}

/** @return class-string<Cat> */
function get_cat_class(): string { return Cat::class; }

function test(): void {
    takes_animal_class(get_cat_class());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag class-string<Cat> passed to class-string<Animal>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_string_literal_naming_subclass() {
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

/** @param class-string<Animal> $cls */
function takes_animal_class(string $cls): void {}

function test(): void {
    takes_animal_class('Cat');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string literal 'Cat' passed to class-string<Animal>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_string_literal_naming_bound_class_itself() {
    let php = r#"<?php
class Animal {}

/** @param class-string<Animal> $cls */
function takes_animal_class(string $cls): void {}

function test(): void {
    takes_animal_class('Animal');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string literal 'Animal' passed to class-string<Animal>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_unresolvable_string_literal_class_string() {
    let php = r#"<?php
class Animal {}

/** @param class-string<Animal> $cls */
function takes_animal_class(string $cls): void {}

function test(): void {
    takes_animal_class('SomeUnknownClass');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should stay silent when the string literal can't be resolved to a class, got: {diags:?}"
    );
}

#[test]
fn flags_string_literal_naming_unrelated_class() {
    let php = r#"<?php
class Animal {}
class Vehicle {}

/** @param class-string<Animal> $cls */
function takes_animal_class(string $cls): void {}

function test(): void {
    takes_animal_class('Vehicle');
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag string literal 'Vehicle' passed to class-string<Animal>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_escaped_backslash_string_literal_naming_subclass() {
    // `'App\\Vehicle'` is the single-quoted spelling of the runtime value
    // `App\Vehicle` (PHP decodes `\\` to `\`). The literal's decoded content,
    // not its source spelling, must resolve to the class.
    let php = r#"<?php
namespace App;

class Animal {}
class Vehicle extends Animal {}

/** @param class-string<\App\Animal> $cls */
function takes_animal_class(string $cls): void {}

function test(): void {
    takes_animal_class('App\\Vehicle');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag 'App\\\\Vehicle' passed to class-string<App\\Animal>, got: {diags:?}"
    );
}

#[test]
fn flags_escaped_backslash_string_literal_naming_unrelated_class() {
    let php = r#"<?php
namespace App;

class Animal {}
class Vehicle {}

/** @param class-string<\App\Animal> $cls */
function takes_animal_class(string $cls): void {}

function test(): void {
    takes_animal_class('App\\Vehicle');
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag 'App\\\\Vehicle' passed to class-string<App\\Animal> once the escaped literal is resolved, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_union_of_class_strings_bound_by_template() {
    // Regression: `$className` iterated over a class-constant array is a
    // union of `class-string`s.  Passing it to a `@template T of Bound`
    // parameter typed `class-string<T>` must bind `T` to the union of the
    // inner classes (checking each against the bound), not fall back to the
    // declared bound.  When the bound is a short name imported from another
    // namespace, that fallback produces a false positive because the short
    // bound name cannot be resolved to its FQN during the hierarchy walk.
    use crate::common::create_psr4_workspace;

    let files = vec![
        (
            "src/Models/Models.php",
            r#"<?php
namespace App\Models;

abstract class AbstractEntity {}
abstract class AbstractRenderable extends AbstractEntity {}
class Page extends AbstractRenderable {}
class CustomPage extends AbstractEntity {}
"#,
        ),
        (
            "src/Services/OrmService.php",
            r#"<?php
namespace App\Services;

use App\Models\AbstractEntity;

class OrmService {
    /**
     * @template T of AbstractEntity
     * @param class-string<T> $class
     * @return T[]
     */
    public function getByQuery(string $class, string $query): array { return []; }
}
"#,
        ),
        (
            "src/Http/ExplorerController.php",
            r#"<?php
namespace App\Http;

use App\Models\CustomPage;
use App\Models\Page;
use App\Services\OrmService;

class ExplorerController {
    public function run(OrmService $orm): void {
        foreach ([Page::class, CustomPage::class] as $className) {
            $rows = $orm->getByQuery($className, 'SELECT 1');
        }
    }
}
"#,
        ),
    ];

    let composer = r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#;
    let (backend, dir) = create_psr4_workspace(composer, &files);
    // Index every file up front, mirroring the CLI's eager scan so the
    // call target and its `@template` docblock are available.
    for (rel_path, php) in &files {
        let file_uri = crate::common::file_uri(&dir.path().join(rel_path));
        backend.update_ast(&file_uri, php);
    }
    let uri = crate::common::file_uri(&dir.path().join("src/Http/ExplorerController.php"));
    let content = files[2].1;
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(&uri, content, &mut diags);
    assert!(
        !has_type_error(&diags),
        "Should not flag a union of class-strings satisfying a template bound, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join(", ")
    );
}

#[test]
fn no_diagnostic_for_class_string_union_param_bound_by_template() {
    // A variable declared `class-string<A|B>` passed to a `class-string<T>`
    // template parameter must bind `T` to the whole union `A|B`, not truncate
    // it to the first member.  Truncation produced a bogus "expects
    // class-string<A>, got A|B" mismatch.
    let php = r#"<?php
class FunctionNode {}
class MethodNode {}

class Builder {
    /**
     * @template T of object
     * @param class-string<T> $className
     * @return T
     */
    public function build(string $className): object { return new $className(); }
}

/** @param class-string<FunctionNode|MethodNode> $mockBuilder */
function demo(Builder $b, string $mockBuilder): void
{
    $b->build($mockBuilder);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag class-string<A|B> passed to class-string<T>, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join(", ")
    );
}

#[test]
fn no_diagnostic_for_string_literal_class_name_expect_exception() {
    let php = r#"<?php
class TestCase {
    /** @param class-string<\Throwable> $exception */
    function expectException(string $exception): void {}

    function test(): void {
        $this->expectException('RuntimeException');
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag 'RuntimeException' passed to class-string<Throwable>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_string_literal_binding_class_string_template() {
    // A string literal naming a class must bind the template `T` to the
    // class it names, not to the literal's own `string` type. Binding to
    // `string` would produce the absurd `class-string<string>` parameter
    // and a guaranteed mismatch against the literal argument.
    let php = r#"<?php
class TestCase {
    /**
     * @template T
     * @param class-string<T> $expected
     * @param mixed $actual
     */
    function assertInstanceOf(string $expected, $actual): void {}

    function test(): void {
        $this->assertInstanceOf('Iterator', $this);
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string literal 'Iterator' bound through class-string<T>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_class_const_binding_class_string_template() {
    // The `::class` argument path must keep binding `T` to the named
    // class, matching the string-literal path.
    let php = r#"<?php
class Animal {}

/**
 * @template T
 * @param class-string<T> $expected
 */
function assert_class(string $expected): void {}

function test(): void {
    assert_class(Animal::class);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Animal::class bound through class-string<T>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_class_const_binding_bare_template() {
    // A template param bound directly from a `::class` argument
    // (`@param T $expected`, no `class-string<>` wrapper) must infer
    // `class-string<T>` — the argument's actual type — not the bare
    // class name. Binding to the bare class produces a spurious
    // "expects Carbon, got class-string<Carbon>" mismatch because the
    // parameter type is compared against the very argument that bound
    // it. This is the `Mockery::type(SomeClass::class)` pattern.
    let php = r#"<?php
class Carbon {}

class Matcher {
    /**
     * @template TExpectedType
     * @param TExpectedType $expected
     */
    public static function type($expected): void {}
}

function test(): void {
    Matcher::type(Carbon::class);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Carbon::class bound through bare @param T, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_class_const_binding_bare_template_function() {
    // The same self-referential binding for a function-level template.
    let php = r#"<?php
class Carbon {}

/**
 * @template TExpectedType
 * @param TExpectedType $expected
 */
function matcher($expected): void {}

function test(): void {
    matcher(Carbon::class);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Carbon::class bound through bare @param T function, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_sibling_class_strings_passed_to_static_bound() {
    let php = r#"<?php
/**
 * @phpstan-type Input array{
 *     type: 'S1'|'S2'|'S3',
 *     data: array<string, mixed>
 * }
 */
abstract class AClass
{
    /**
     * @param Input $data
     * @return array<string, mixed>
     */
    public static function foo(array $data): array
    {
        return match ($data["type"]) {
            "S1" => static::bar(SClass1::class, $data["data"]),
            "S2" => static::bar(SClass2::class, $data["data"]),
            "S3" => static::bar(SClass3::class, $data["data"]),
        };
    }

    /**
     * @param class-string<static> $class
     * @param array<string, mixed> $data
     * @return array<string, mixed>
     */
    private static function bar(string $class, array $data): array
    {
        return $data;
    }
}

final class SClass1 extends AClass {}
final class SClass2 extends AClass {}
final class SClass3 extends AClass {}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag sibling class-string constants passed to class-string<static>, got: {diags:?}"
    );
}

#[test]
fn diagnose_unrelated_class_string_passed_to_static_bound() {
    let php = r#"<?php
abstract class Base273 {
    /** @param class-string<static> $class */
    private static function make(string $class): void {}

    public static function run(): void {
        static::make(Unrelated273::class);
    }
}

final class Child273 extends Base273 {}
final class Unrelated273 {}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag unrelated class-string passed to class-string<static>"
    );
}

#[test]
fn no_diagnostic_for_child_class_string_via_explicit_call() {
    let php = r#"<?php
abstract class Base273b {
    /** @param class-string<static> $class */
    public static function make(string $class): void {}
}

final class Child273b extends Base273b {}

function test273b(): void {
    Base273b::make(Child273b::class);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag child class-string passed to class-string<static> via explicit call, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_self_class_string_to_static_bound() {
    let php = r#"<?php
abstract class Base273c {
    /** @param class-string<static> $class */
    private static function make(string $class): void {}

    public static function run(): void {
        self::make(static::class);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag static::class passed to class-string<static> via self:: call, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// New rules: iterable<...> accepts arrays
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_diagnostic_for_array_to_iterable_generic() {
    let php = r#"<?php
/** @param iterable<mixed> $items */
function takes_iterable_generic(iterable $items): void {}

function test(): void {
    $arr = [1, 2, 3];
    takes_iterable_generic($arr);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag array passed to iterable<mixed>, got: {diags:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Template parameter detection
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_false_positive_for_method_level_template_with_literal() {
    // PHPUnit's assertEquals has @template ExpectedType with
    // @param ExpectedType $expected.  When the argument is a string
    // literal, resolve_arg_text_to_type resolves it to `string` and
    // build_method_template_subs substitutes ExpectedType → string.
    // The param type becomes `string`, matching the argument.
    let php = r#"<?php
class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    public function assertEquals(mixed $expected, mixed $actual): void {}
}

function test(): void {
    $t = new TestCase();
    $t->assertEquals("hello", "world");
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string literal passed to method-level @template param, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_phpunit_assert_same_static() {
    // Real-world PHPUnit pattern: assertSame is a final public static
    // method with @template ExpectedType and @param ExpectedType $expected.
    let php = r#"<?php
class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual, string $message = ''): void {}
}

class MyTest extends TestCase {
    public function testFoo(): void {
        self::assertSame("hello", "world");
        static::assertSame(42, 42);
        TestCase::assertSame(true, false);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag literals passed to PHPUnit assertSame @template param, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_self_assert_same_with_enum_and_property() {
    // Real-world PHPUnit pattern: self::assertSame with enum cases,
    // variables, property accesses, and integer literals as arguments.
    // All of these should have ExpectedType substituted correctly.
    let php = r#"<?php
enum VerificationType { case SMS; case Email; }
enum VerificationState { case Pending; case Done; }

class VerificationCode {
    public VerificationType $type;
    public VerificationState $state;
    public int $attempts;
    public string $identifier;
}

class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual, string $message = ''): void {}
}

class MyTest extends TestCase {
    public function testSend(): void {
        $expectedPhoneNumber = '+4530694258';
        $verificationCode = new VerificationCode();

        self::assertSame($expectedPhoneNumber, $verificationCode->identifier);
        self::assertSame(VerificationType::SMS, $verificationCode->type);
        self::assertSame(VerificationState::Pending, $verificationCode->state);
        self::assertSame(0, $verificationCode->attempts);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "Should not flag enum cases, variables, property access, or int literals \
         passed to self::assertSame @template param, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_self_assert_same_with_untyped_class_const() {
    // Real-world PHPUnit pattern: static::assertSame(Command::INVALID, $x)
    // where INVALID is an *untyped* class constant with an int value.
    // The template param must bind to the constant's value type (int),
    // not the constant's owning class (Command).
    let php = r#"<?php
class Command {
    const SUCCESS = 0;
    const INVALID = 23;
}

class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual, string $message = ''): void {}
}

class MyTest extends TestCase {
    public function testExitCode(): void {
        $exitCode = 23;
        static::assertSame(Command::INVALID, $exitCode);
        self::assertSame(Command::SUCCESS, 0);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "Untyped class constant argument should bind the template param to \
         its value type (int), not the owning class, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_method_template_with_property_access_arg() {
    // When the first argument to a method-level @template method is
    // $var->prop (property access on a non-$this variable), the
    // template param should be substituted from the property's type.
    let php = r#"<?php
class Order {
    public string $name;
    public int $quantity;
}

class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual, string $message = ''): void {}
}

class MyTest extends TestCase {
    public function testOrder(): void {
        $order = new Order();
        self::assertSame($order->name, "foo");
        self::assertSame($order->quantity, 42);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "Should not flag $var->prop passed to method-level @template param, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_method_template_with_method_call_arg() {
    // When the first argument to a method-level @template method is
    // a method call like $obj->getName(), the template param should
    // be substituted from the method's return type.
    let php = r#"<?php
class Helper {
    public function getText(): string { return "hello"; }
}

class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual, string $message = ''): void {}
}

class MyTest extends TestCase {
    private Helper $helper;
    public function testHelper(): void {
        self::assertSame($this->helper->getText(), "world");
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "Should not flag $this->helper->getText() passed to method-level @template param, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_when_template_argument_is_its_own_sole_binding_site() {
    // A template param that is bound only by the parameter being
    // checked is circular: the substituted parameter type came from
    // resolving that exact argument, so comparing the argument to it
    // again — through a resolver that may disagree with the one used
    // for template binding — can only produce a false positive (see
    // bugs.md B4). This mirrors the real-world PHPUnit pattern
    // `assertSame(url('/login'), $x)`, where `url()`'s conditional
    // return type resolves differently for the two passes: the
    // template-binding pass sees `UrlGenerator`, the argument-type pass
    // sees `string`.
    let php = r#"<?php
class UrlGenerator {}

/**
 * @return ($path is null ? UrlGenerator : string)
 */
function url(?string $path = null): UrlGenerator|string {}

class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual, string $message = ''): void {}
}

class MyTest extends TestCase {
    public function testLogin(): void {
        self::assertSame(url('/login'), 'https://example.test/login');
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "Should not flag an argument against a parameter type substituted from that \
         same argument, got: {msgs:?}"
    );
}

#[test]
fn template_conditional_drops_the_tested_type_from_its_other_branch() {
    // `T` is bound to the whole argument, but the else branch is only
    // reached by its non-`false` part, so the call returns `Found`
    // (and `'str'` from the second argument binding `T` as well).
    let php = r#"<?php
class Found {}

class Wrapper {
    /**
     * @template T
     * @param T $result
     * @return ($result is false ? never : T)
     */
    public function throwOnFailure($result) { return $result; }

    /**
     * @template T
     * @param T $a
     * @param T $b
     * @return ($a is not false ? T : never)
     */
    public function either($a, $b) { return $a; }
}

/**
 * @template T
 * @param T $result
 * @return ($result is false ? never : T)
 */
function throwOnFailure($result) { return $result; }

function takesInt(int $i): void {}

/** @param Found|false $v */
function test(Wrapper $w, $v): void {
    takesInt($w->throwOnFailure($v));
    takesInt(throwOnFailure($v));
    takesInt($w->either($v, 'str'));
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(msgs.len(), 3, "got: {msgs:?}");
    assert!(msgs.iter().all(|m| !m.contains("false")), "got: {msgs:?}");
    assert!(msgs[2].contains("got Found|'str'"), "got: {msgs:?}");
}

#[test]
fn no_false_positive_when_the_other_binding_site_was_not_passed() {
    // Laravel's `travelTo` names `TDate` in both `$date` and the optional
    // `$callback`'s callable signature. A call that passes only the date
    // binds `TDate` from that one argument, so checking the argument
    // against the substitution is exactly as circular as it would be if
    // `$callback` did not exist — the second binding site contributes
    // nothing when the caller leaves it out.
    let php = r#"<?php
class Carbon {
    public static function create(int $year): ?Carbon { return null; }
}

class TestCase {
    /**
     * @template TReturn of mixed
     * @template TDate of \DateTimeInterface|\Closure|Carbon|string|bool|null
     * @param  TDate  $date
     * @param  (callable(TDate): TReturn)|null  $callback
     * @return ($callback is null ? void : TReturn)
     */
    public function travelTo($date, $callback = null) {}
}

class MyTest extends TestCase {
    public function testTime(): void {
        $this->travelTo(Carbon::create(2024));
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "The unfilled second binding site is not an independent check, got: {msgs:?}"
    );
}

#[test]
fn skipping_a_self_bound_parameter_leaves_the_rest_of_the_call_checked() {
    // Only the parameter the template was bound from goes unchecked. The
    // ordinary parameters beside it are unaffected.
    let php = r#"<?php
class Carbon {
    public static function create(int $year): ?Carbon { return null; }
}

class TestCase {
    /**
     * @template TDate of Carbon|string
     * @param  TDate  $date
     * @param  (callable(TDate): void)|null  $callback
     */
    public function travelTo($date, $callback = null, int $times = 1) {}
}

class MyTest extends TestCase {
    public function testTime(): void {
        $this->travelTo(Carbon::create(2024), null, 'not an int');
    }
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "a string argument does not satisfy the `int $times` parameter"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// `@phpstan-assert` naming a method template the call's arguments bind
// ═══════════════════════════════════════════════════════════════════════════

/// PHPUnit's `assertSame()` signature: the template is bound by the
/// `$expected` argument, and `$actual` is asserted equal to it.
const ASSERT_SAME: &str = r#"
abstract class Assert {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     * @phpstan-assert =ExpectedType $actual
     */
    public static function assertSame(mixed $expected, mixed $actual): void {}

    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     * @phpstan-assert ExpectedType $actual
     */
    public static function assertInstanceOf(string $expected, mixed $actual): void {}

    /**
     * @template ExpectedType
     * @phpstan-assert ExpectedType $actual
     */
    public static function assertUnbound(mixed $actual): void {}
}
abstract class TestCase extends Assert {}
"#;

#[test]
fn equality_assertion_binds_its_template_from_a_static_call() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class AssertSame {{
    public function run(string $line): int {{
        $width = \strlen($line);
        Assert::assertSame(4, $width);
        return $this->half($width);
    }}
    private function half(int $n): int {{ return \intdiv($n, 2); }}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "`assertSame(4, $width)` must not narrow an int to object, got: {msgs:?}"
    );
}

#[test]
fn equality_assertion_binds_its_template_from_an_instance_call() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class WidthTest extends TestCase {{
    public function testWidth(string $line): void {{
        $width = \strlen($line);
        $this->assertSame(4, $width);
        self::assertSame(4, $width);
        $this->half($width);
    }}
    private function half(int $n): int {{ return \intdiv($n, 2); }}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "`$this->assertSame(4, $width)` must not narrow an int to object, got: {msgs:?}"
    );
}

#[test]
fn equality_assertion_narrows_a_union_to_the_bound_type() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class WidthTest extends TestCase {{
    public function testWidth(int|string $width): void {{
        $this->assertSame(4, $width);
        $this->half($width);
    }}
    private function half(int $n): int {{ return \intdiv($n, 2); }}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "`assertSame(4, $width)` proves `int|string $width` an int, got: {msgs:?}"
    );
}

#[test]
fn equality_assertion_to_a_float_narrows_a_union_to_float() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class RatioTest extends TestCase {{
    public function testRatio(int|float|string $ratio): void {{
        $this->assertSame(1.5, $ratio);
        $this->scale($ratio);
    }}
    private function scale(float $by): float {{ return $by * 2; }}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "`assertSame(1.5, $ratio)` proves `int|float|string $ratio` a float, got: {msgs:?}"
    );
}

#[test]
fn literal_float_assertion_narrows_to_float() {
    let php = r#"<?php
declare(strict_types=1);
final class Ratio {
    /** @phpstan-assert 1.5 $x */
    public static function assertHalf(mixed $x): void {}
    public function run(int|float|string $r): void {
        self::assertHalf($r);
        $this->scale($r);
        $this->half($r);
    }
    private function scale(float $by): float { return $by * 2; }
    private function half(int $n): int { return \intdiv($n, 2); }
}
"#;
    let diags = collect_with_full_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "asserted to be `1.5`, `$r` is that float: only the int parameter objects, got: {msgs:?}"
    );
    assert!(
        msgs[0].contains("($n)") && msgs[0].ends_with("got 1.5"),
        "got: {msgs:?}"
    );
}

#[test]
fn equality_assertion_to_a_string_still_reports_an_int_parameter() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class WidthTest extends TestCase {{
    public function testWidth(int|string $width): void {{
        $this->assertSame('four', $width);
        $this->half($width);
    }}
    private function half(int $n): int {{ return \intdiv($n, 2); }}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().any(|m| m.ends_with("got 'four'")),
        "a value asserted to be a string does not satisfy an int parameter, got: {msgs:?}"
    );
}

#[test]
fn class_string_template_assertion_narrows_to_the_named_class() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
class Animal {{}}
final class Dog extends Animal {{}}
final class PetTest extends TestCase {{
    public function testPet(Animal $pet): void {{
        $this->assertInstanceOf(Dog::class, $pet);
        $this->walk($pet);
    }}
    private function walk(Dog $dog): void {{}}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "`assertInstanceOf(Dog::class, $pet)` proves `$pet` a Dog, got: {msgs:?}"
    );
}

#[test]
fn equality_assertion_on_a_class_constant_asserts_the_string() {
    // `@param ExpectedType $expected` takes the value, so `Dog::class`
    // binds the class name, and `$name` stays a string rather than
    // becoming a `Dog`.
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class Dog {{}}
final class NameTest extends TestCase {{
    public function testName(string $name): void {{
        $this->assertSame(Dog::class, $name);
        $this->walk($name);
    }}
    private function walk(Dog $dog): void {{}}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().any(|m| m.ends_with("got 'Dog'")),
        "a class name is a string, not an instance, got: {msgs:?}"
    );
}

#[test]
fn unbound_template_assertion_keeps_the_previous_type() {
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class WidthTest extends TestCase {{
    public function testWidth(string $line): void {{
        $width = \strlen($line);
        $this->assertUnbound($width);
        $this->half($width);
    }}
    private function half(int $n): int {{ return \intdiv($n, 2); }}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        !has_type_error(&diags),
        "a template no argument binds says nothing about `$width`, got: {msgs:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// Class-level template parameter substitution
// ═══════════════════════════════════════════════════════════════════════════

#[test]
fn no_false_positive_for_class_level_template_param() {
    // When a class declares @template T and a method has @param T $item,
    // the type_error diagnostic should substitute T with the concrete type
    // from the variable's generic type annotation (e.g. Collection<User>).
    let php = r#"<?php
/**
 * @template T
 */
class Collection {
    /** @param T $item */
    public function add($item): void {}
}

class User {}

function test(): void {
    /** @var Collection<User> $users */
    $users = new Collection();
    $users->add(new User());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag User passed to Collection<User>::add(), got: {diags:?}"
    );
}

#[test]
fn flags_wrong_type_for_class_level_template_param() {
    // After class-level template substitution, passing the wrong type
    // should still produce a diagnostic.
    let php = r#"<?php
/**
 * @template T
 */
class TypedBox {
    /** @param T $value */
    public function set($value): void {}
}

class Apple {}
class Orange {}

function test(): void {
    /** @var TypedBox<Apple> $box */
    $box = new TypedBox();
    $box->set(new Orange());
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected type error for Orange passed to TypedBox<Apple>::set(), got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_level_template_with_two_params() {
    // Two-parameter generic: Collection<TKey, TValue> with both substituted.
    let php = r#"<?php
/**
 * @template TKey
 * @template TValue
 */
class Map {
    /** @param TKey $key */
    public function get($key): void {}

    /** @param TValue $value */
    public function put($value): void {}
}

class Product {}

function test(): void {
    /** @var Map<string, Product> $map */
    $map = new Map();
    $map->put(new Product());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Product passed to Map<string, Product>::put(), got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_template_nullable_param() {
    // Template param used in a nullable union: T|null should accept T.
    let php = r#"<?php
/**
 * @template T
 */
class Optional {
    /** @param T|null $value */
    public function set($value): void {}
}

class Item {}

function test(): void {
    /** @var Optional<Item> $opt */
    $opt = new Optional();
    $opt->set(new Item());
    $opt->set(null);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Item or null passed to Optional<Item>::set(T|null), got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_template_inherited_method() {
    // Template substitution should work through inherited methods too.
    let php = r#"<?php
/**
 * @template T
 */
class BaseRepo {
    /** @param T $entity */
    public function save($entity): void {}
}

/**
 * @extends BaseRepo<User>
 */
class UserRepo extends BaseRepo {}

class User {}

function test(): void {
    $repo = new UserRepo();
    $repo->save(new User());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag User passed to UserRepo::save() (inherited from BaseRepo<User>), got: {diags:?}"
    );
}

#[test]
fn method_level_template_with_variable_arg() {
    // Method-level @template where the argument is a variable whose type
    // can be resolved (not a literal).  build_method_template_subs can
    // resolve $user to User via resolve_arg_text_to_type.
    let php = r#"<?php
class TestCase {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     * @param ExpectedType $actual
     */
    public function assertEquals($expected, $actual): void {}
}

class User {}

function test(): void {
    $t = new TestCase();
    $expected = new User();
    $actual = new User();
    $t->assertEquals($expected, $actual);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag matching variable types for method-level template, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_closure_literal_to_template_param() {
    // When a method declares @template TClosure of \Closure and the
    // call-site argument is a closure/arrow function literal, the
    // template should be substituted with Closure so no false positive
    // is emitted.
    let php = r#"<?php
class Mockery {
    /**
     * @template TClosure of \Closure
     * @param TClosure $closure
     * @return void
     */
    public static function on($closure): void {}
}

function test(): void {
    Mockery::on(fn(array $query): bool => true);
    Mockery::on(function (int $x): string { return "hi"; });
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag closure literal passed to @template TClosure of \\Closure, got: {diags:?}"
    );
}

// ─── Interface → concrete implementor: MAYBE (reverse hierarchy) ────────────

#[test]
fn flags_interface_arg_to_concrete_param() {
    // CarbonInterface passed where Carbon is expected: any other
    // implementation of the interface would be a type error, so the
    // downcast is reported rather than assumed to work out.
    let php = r#"<?php
interface CarbonInterface {}
class Carbon implements CarbonInterface {}

function takes_carbon(Carbon $c): void {}

function test(CarbonInterface $ci): void {
    takes_carbon($ci);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag interface arg passed to concrete param, got: {diags:?}"
    );
}

#[test]
fn flags_parent_arg_to_child_param() {
    // Parent class passed where a child is expected.  Nothing proves the
    // value is the child, so the downcast is reported.
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

function takes_cat(Cat $c): void {}

function test(Animal $a): void {
    takes_cat($a);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag parent arg to child param, got: {diags:?}"
    );
}

/// An `instanceof` check ahead of the call proves the narrower type, and
/// then the same call is fine.
#[test]
fn no_diagnostic_for_parent_arg_narrowed_by_instanceof() {
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

function takes_cat(Cat $c): void {}

function test(Animal $a): void {
    if ($a instanceof Cat) {
        takes_cat($a);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "instanceof-narrowed parent should satisfy the child param, got: {diags:?}"
    );
}

// ─── Final class: reverse direction is NO ───────────────────────────────────

#[test]
fn flags_final_class_arg_to_child_param() {
    // A final class cannot have subtypes, so if `Jack` is final and
    // does not extend `JackSparrow`, it is definitely NOT a
    // JackSparrow.  The reverse-direction MAYBE does not apply.
    let php = r#"<?php
final class Jack {}
class JackSparrow {}

function takes_sparrow(JackSparrow $j): void {}

function test(Jack $j): void {
    takes_sparrow($j);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag final class that is not a subtype (NO), got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_final_class_that_implements_interface() {
    // A final class that implements the expected interface is
    // definitely compatible (direction 1: arg extends param → YES).
    let php = r#"<?php
interface Printable {}
final class Report implements Printable {}

function takes_printable(Printable $p): void {}

function test(): void {
    $r = new Report();
    takes_printable($r);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Final class implementing interface should be accepted (YES), got: {diags:?}"
    );
}

#[test]
fn flags_final_class_to_unrelated_interface() {
    // A final class that does NOT implement the interface is
    // definitely wrong — it can't be narrowed to anything else.
    let php = r#"<?php
interface Serializable {}
final class Rock {}

function takes_serializable(Serializable $s): void {}

function test(Rock $r): void {
    takes_serializable($r);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Final class not implementing interface should be flagged (NO), got: {diags:?}"
    );
}

// ─── object and stdClass are not universal supertypes ───────────────────────

#[test]
fn no_diagnostic_for_object_arg_to_specific_class() {
    // `object` passed where a specific class is expected is MAYBE.
    // The developer may have narrowed via instanceof before the call.
    // We flag `$obj->method()` as unknown-member instead — that's
    // where the developer learns they need better types.
    let php = r#"<?php
class User {}

function takes_user(User $u): void {}

function test(object $o): void {
    takes_user($o);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "object to specific class should be MAYBE (silent), got: {diags:?}"
    );
}

#[test]
fn flags_stdclass_to_unrelated_class() {
    // stdClass is a concrete class, not a universal parent.
    // Passing stdClass where User is expected is wrong.
    let php = r#"<?php
class User {}

function takes_user(User $u): void {}

function test(): void {
    $o = new \stdClass();
    takes_user($o);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "Should flag stdClass passed to unrelated class param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_specific_class_to_object_param() {
    // Any class instance IS an object — this is always valid.
    let php = r#"<?php
class User {}

function takes_object(object $o): void {}

function test(): void {
    $u = new User();
    takes_object($u);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should accept class instance passed to object param, got: {diags:?}"
    );
}

// ─── Non-final parent with unrelated child: MAYBE ───────────────────────────

#[test]
fn flags_non_final_parent_where_sibling_subclass_expected() {
    // A value typed as the shared parent could be either sibling, so
    // passing it where one of them is declared is a downcast.
    let php = r#"<?php
class Animal {}
class Dog extends Animal {}
class Cat extends Animal {}

function takes_dog(Dog $d): void {}

function test(Animal $a): void {
    takes_dog($a);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag parent passed where a sibling subclass is declared, got: {diags:?}"
    );
}

// ─── Hierarchy resolution: Collection implements Countable ──────────────────

#[test]
fn no_diagnostic_for_collection_implementing_countable() {
    // Collection implements Countable.  The hierarchy check should
    // resolve this through the class loader without needing a
    // blanket "any object → Countable" rule.
    let php = r#"<?php
interface Countable {
    public function count(): int;
}
class Collection implements Countable {
    public function count(): int { return 0; }
}

function takes_countable(Countable $c): void {}

function test(): void {
    $col = new Collection();
    takes_countable($col);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Collection implementing Countable should be accepted via hierarchy, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_generic_collection_to_countable() {
    // Generic Collection<int, User> still implements Countable.
    // The base_name() of Generic("Collection", [int, User]) is
    // "Collection", and the hierarchy walk should find Countable.
    let php = r#"<?php
interface Countable {
    public function count(): int;
}

/** @template T */
class Collection implements Countable {
    public function count(): int { return 0; }
}

/** @param Collection<int, string> $items */
function takes_countable(Countable $c): void {}

function test(): void {
    /** @var Collection<int, string> $col */
    $col = new Collection();
    takes_countable($col);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Generic Collection<int, string> implementing Countable should be accepted, got: {diags:?}"
    );
}

// ── Transitive interface inheritance ────────────────────────────────────────

#[test]
fn no_diagnostic_for_transitive_interface_inheritance() {
    // ResponseInterface extends MessageInterface.
    // Response implements ResponseInterface.
    // Passing Response where MessageInterface is expected should
    // succeed via transitive interface walk.
    let php = r#"<?php
interface MessageInterface {
    public function getBody(): string;
}
interface ResponseInterface extends MessageInterface {
    public function getStatusCode(): int;
}
class Response implements ResponseInterface {
    public function getBody(): string { return ''; }
    public function getStatusCode(): int { return 200; }
}

function takes_message(MessageInterface $msg): void {}

function test(): void {
    $r = new Response();
    takes_message($r);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Response implementing ResponseInterface (extends MessageInterface) should be accepted, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_deep_transitive_interface() {
    // A extends B extends C extends D.
    // Class implements A.
    // Passing Class where D is expected should work through
    // the full transitive interface chain.
    let php = r#"<?php
interface D {}
interface C extends D {}
interface B extends C {}
interface A extends B {}
class Impl implements A {}

function takes_d(D $x): void {}

function test(): void {
    $impl = new Impl();
    takes_d($impl);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Class implementing A (extends B extends C extends D) should satisfy D, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_parent_class_transitive_interface() {
    // Parent class implements an interface that extends another.
    // Child class should satisfy the grandparent interface.
    let php = r#"<?php
interface Base {}
interface Middle extends Base {}
class Parent1 implements Middle {}
class Child extends Parent1 {}

function takes_base(Base $x): void {}

function test(): void {
    $c = new Child();
    takes_base($c);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Child (extends Parent1 implements Middle extends Base) should satisfy Base, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_multi_extends_interface() {
    // Interface extends multiple parent interfaces.
    // Class implementing the child interface should satisfy any parent.
    let php = r#"<?php
interface Readable {}
interface Writable {}
interface ReadWritable extends Readable, Writable {}
class Stream implements ReadWritable {}

function takes_readable(Readable $r): void {}
function takes_writable(Writable $w): void {}

function test(): void {
    $s = new Stream();
    takes_readable($s);
    takes_writable($s);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Stream implementing ReadWritable (extends Readable, Writable) should satisfy both, got: {diags:?}"
    );
}

// ── Array slice covariance ──────────────────────────────────────────────────

#[test]
fn no_diagnostic_for_array_slice_subclass() {
    // Child[] should be accepted where Parent[] is expected.
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

/** @param Animal[] $items */
function takes_animals(array $items): void {}

function test(): void {
    /** @var Cat[] $cats */
    $cats = [];
    takes_animals($cats);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Cat[] should be accepted where Animal[] is expected, got: {diags:?}"
    );
}

// ── Object-like arg to callable param ───────────────────────────────────────

#[test]
fn no_diagnostic_for_object_to_callable_param() {
    // An object might implement __invoke, making it callable.
    // We can't verify this statically, so stay silent (MAYBE).
    let php = r#"<?php
class MyHandler {}

function takes_callable(callable $fn): void {}

function test(): void {
    $handler = new MyHandler();
    takes_callable($handler);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Object passed to callable param should be MAYBE (might have __invoke), got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_object_to_callable_union() {
    // When param is callable|array and arg is an object, the union
    // recursion should check each branch.  The callable branch
    // should accept the object (MAYBE via __invoke).
    let php = r#"<?php
class Sequence {}

/** @param callable|array<string, mixed> $state */
function apply_state(callable|array $state): void {}

function test(): void {
    $seq = new Sequence();
    apply_state($seq);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Object passed to callable|array union should be accepted (MAYBE), got: {diags:?}"
    );
}

// ── BackedEnum hierarchy ────────────────────────────────────────────────────

#[test]
fn no_diagnostic_for_backed_enum_to_backed_enum_param() {
    // A specific backed enum should be accepted where BackedEnum
    // is expected, since all backed enums implement BackedEnum.
    let php = r#"<?php
interface BackedEnum {}
enum Color: string implements BackedEnum {
    case Red = 'red';
    case Blue = 'blue';
}

function takes_backed_enum(BackedEnum $e): void {}

function test(): void {
    $c = Color::Red;
    takes_backed_enum($c);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Backed enum implementing BackedEnum should be accepted, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_list_of_backed_enum_to_array_int_backed_enum() {
    // list<Color> should be accepted where array<int, BackedEnum>
    // is expected, combining list↔array and enum hierarchy rules.
    let php = r#"<?php
interface BackedEnum {}
enum Color: string implements BackedEnum {
    case Red = 'red';
    case Blue = 'blue';
}

/** @param array<int, BackedEnum> $items */
function takes_backed_enums(array $items): void {}

function test(): void {
    /** @var list<Color> $colors */
    $colors = [Color::Red, Color::Blue];
    takes_backed_enums($colors);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "list<Color> should be accepted where array<int, BackedEnum> is expected, got: {diags:?}"
    );
}

// ── Implicit BackedEnum/UnitEnum interface on enums ─────────────────────────

#[test]
fn no_diagnostic_for_backed_enum_implicit_backed_enum_interface() {
    // PHP backed enums automatically implement BackedEnum.
    // The parser adds this implicit interface so the hierarchy check
    // recognises the relationship.
    let php = r#"<?php
interface UnitEnum {}
interface BackedEnum extends UnitEnum {}

enum Status: string {
    case Active = 'active';
    case Inactive = 'inactive';
}

function takes_backed_enum(BackedEnum $e): void {}

function test(): void {
    takes_backed_enum(Status::Active);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "String-backed enum should satisfy BackedEnum via implicit interface, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_unit_enum_implicit_unit_enum_interface() {
    // PHP enums without a backing type automatically implement UnitEnum.
    let php = r#"<?php
interface UnitEnum {}

enum Suit {
    case Hearts;
    case Diamonds;
}

function takes_unit_enum(UnitEnum $e): void {}

function test(): void {
    takes_unit_enum(Suit::Hearts);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Unit enum should satisfy UnitEnum via implicit interface, got: {diags:?}"
    );
}

// ── Anonymous class arguments ───────────────────────────────────────────────

#[test]
fn no_diagnostic_for_anonymous_class_extending_expected_type() {
    // `new class extends Foo { … }` passed where Foo is expected.
    // Anonymous classes can't be verified reliably (synthetic names
    // aren't globally indexed), so we stay silent.
    let php = r#"<?php
class Model {
    public function save(): void {}
}

function takes_model(Model $m): void {}

function test(): void {
    $anon = new class extends Model {};
    takes_model($anon);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Anonymous class extending Model should be accepted where Model is expected, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_anonymous_class_implementing_interface() {
    // `new class implements Iface { … }` passed where Iface is expected.
    let php = r#"<?php
interface Renderable {
    public function render(): string;
}

function takes_renderable(Renderable $r): void {}

function test(): void {
    $anon = new class implements Renderable {
        public function render(): string { return ''; }
    };
    takes_renderable($anon);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Anonymous class implementing Renderable should be accepted, got: {diags:?}"
    );
}

/// `($this->highlight)(…)` invokes the closure the property holds, so its
/// arguments are checked against the closure's signature and never against
/// a method that happens to share the property's name.
#[test]
fn invoked_property_arguments_checked_against_closure_not_method() {
    let php = r#"<?php
class A {}
class B {}
final class Highlighter
{
    /** @var \Closure(A, B): void */
    private \Closure $highlight;
    public function highlight(int $x, int $y): void {}
    public function run(A $a, B $b): void
    {
        ($this->highlight)($a, $b);
    }
}
"#;
    let diags = collect(php);
    assert!(!has_type_error(&diags), "{diags:#?}");

    let php = r#"<?php
class A {}
class B {}
final class Highlighter
{
    /** @var \Closure(A, B): void */
    private \Closure $highlight;
    public function highlight(B $x, B $y): void {}
    public function run(B $b): void
    {
        ($this->highlight)($b, $b);
    }
}
"#;
    let diags = collect(php);
    let errors = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(errors.len(), 1, "{diags:#?}");
}

/// A callable read from a property or an array element is called with its
/// own signature, whichever way the value is reached.
#[test]
fn callable_held_by_property_or_element_checks_argument_types() {
    let php = r#"<?php
declare(strict_types=1);
final class Formatter
{
    /** @var \Closure(string): string */
    private \Closure $format;
    /** @var (\Closure(string): string)|null */
    private static ?\Closure $shared = null;
    /** @var array<string, \Closure(string): string> */
    private array $named = [];
    /** @var array<string, callable(string): string> */
    private static array $registry = [];

    /**
     * @param list<\Closure(string): string> $all
     * @param list<callable(string): string> $callables
     * @param array{a: callable(string): string} $shape
     * @param array<string, list<callable(string): string>> $nested
     */
    public function run(array $all, array $callables, array $shape, array $nested, int $i): void
    {
        ($this->format)(ARG);
        (self::$shared)(ARG);
        $all[0](ARG);
        $all[$i](ARG);
        $callables[0](ARG);
        $shape['a'](ARG);
        $nested['x'][0](ARG);
        $this->named['x'](ARG);
        ($this->named['x'])(ARG);
        self::$registry['x'](ARG);
    }
}
"#;
    let diags = collect(&php.replace("ARG", "1"));
    let errors = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(errors.len(), 10, "{diags:#?}");

    let diags = collect(&php.replace("ARG", "'a'"));
    assert!(!has_type_error(&diags), "{diags:#?}");
}

/// A named argument to a callable whose type names its parameters is
/// checked against the parameter it names, not the one in its position.
#[test]
fn named_argument_to_callable_type_checks_the_named_parameter() {
    let php = r#"<?php
declare(strict_types=1);
final class Greeter
{
    /** @var \Closure(string $name, int $times): string */
    private \Closure $handler;

    /** @param list<\Closure(string $name, int $times): string> $handlers */
    public function run(array $handlers): void
    {
        $handlers[0](times: TIMES, name: NAME);
        ($this->handler)(times: TIMES, name: NAME);
    }
}
"#;
    let ok = php.replace("TIMES", "2").replace("NAME", "'Alice'");
    let diags = collect(&ok);
    assert!(diags.is_empty(), "{diags:#?}");

    let wrong = php.replace("TIMES", "'two'").replace("NAME", "'Alice'");
    let diags = collect(&wrong);
    assert_eq!(type_error_count(&diags), 2, "{diags:#?}");
}

// ─── Type guard narrowing ──────────────────────────────────────────────

#[test]
fn no_diagnostic_when_is_string_guard_narrows_before_call() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(mixed $val): void {
    if (!is_string($val)) {
        return;
    }
    takes_string($val);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "is_string guard should narrow mixed to string, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_when_instanceof_guard_narrows_before_call() {
    let php = r#"<?php
class Foo {}
function takes_foo(Foo $f): void {}

function test(mixed $val): void {
    if (!($val instanceof Foo)) {
        throw new \Exception('not Foo');
    }
    takes_foo($val);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "instanceof guard should narrow mixed to Foo, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_when_null_coalesce_with_throw_narrows() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(array $params): void {
    $authToken = $params['authToken'] ?? null;
    if (!$authToken || !is_string($authToken)) {
        throw new \Exception('missing');
    }
    takes_string($authToken);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Guard clause with throw should narrow type before call site, got: {diags:?}"
    );
}

// ─── Mismatches only a `null` or `false` causes (possibly-empty-mismatches) ───

/// Every kind of type mismatch in `php`, with the setting as given; `None`
/// leaves it unset, which is what a project without the key gets.
fn type_mismatches(php: &str, possibly_empty_mismatches: Option<bool>) -> Vec<Diagnostic> {
    let backend = create_test_backend();
    let uri = "file:///possibly_empty.php";
    let mut cfg = backend.config();
    cfg.diagnostics.possibly_empty_mismatches = possibly_empty_mismatches;
    backend.set_config(cfg);
    backend.update_ast(uri, php);
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut diags);
    backend.collect_return_type_diagnostics(uri, php, &mut diags);
    backend.collect_property_type_diagnostics(uri, php, &mut diags);
    diags
}

const POSSIBLY_EMPTY: &str = r#"<?php
declare(strict_types=1);
function takes_string(string $s): void {}

class Holder {
    public string $name = '';

    public function run(
        ?string $a,
        string|null $b,
        string|false $c,
        string|false|null $d,
        ?string $e,
        string|false $f,
        string|false $g,
    ): string {
        takes_string($a);
        takes_string($b);
        takes_string($c);
        takes_string($d);
        $this->name = $e;
        $this->name = $f;
        return $g;
    }
}
"#;

#[test]
fn a_mismatch_only_null_or_false_causes_is_not_reported_by_default() {
    let diags = type_mismatches(POSSIBLY_EMPTY, None);
    assert!(diags.is_empty(), "got {diags:?}");
}

#[test]
fn switching_the_report_off_is_the_same_as_the_default() {
    let diags = type_mismatches(POSSIBLY_EMPTY, Some(false));
    assert!(diags.is_empty(), "got {diags:?}");
}

#[test]
fn opting_in_reports_arguments_returns_and_properties_as_errors() {
    let diags = type_mismatches(POSSIBLY_EMPTY, Some(true));
    let codes: Vec<_> = diags
        .iter()
        .map(|d| match &d.code {
            Some(Code::String(code)) => code.as_str(),
            other => panic!("unexpected code {other:?}"),
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            "type_mismatch_argument",
            "type_mismatch_argument",
            "type_mismatch_argument",
            "type_mismatch_argument",
            "type_mismatch_return",
            "type_mismatch_property",
            "type_mismatch_property",
        ],
        "got {diags:?}"
    );
    assert!(
        diags
            .iter()
            .all(|d| d.severity == Some(DiagnosticSeverity::Error)),
        "got {diags:?}"
    );
}

#[test]
fn opting_in_names_the_member_that_fails() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(mixed $password): void {
    if ($password !== null && ! is_string($password)) {
        throw new \Exception('bad');
    }
    takes_string($password);
}
"#;
    let diags = type_mismatches(php, Some(true));
    assert_eq!(diags.len(), 1, "got {diags:?}");
    let message = message_text(&diags[0].message);
    assert!(
        message.contains("null does not satisfy string"),
        "{message}"
    );
}

/// Another member failing makes the code wrong for a value that is not
/// empty, so the setting has no say in it.
#[test]
fn a_mismatch_some_other_member_causes_is_always_reported() {
    let php = r#"<?php
declare(strict_types=1);
function takes_string(string $s): void {}

class Holder {
    public string $name = '';

    public function run(
        ?array $a,
        array|string $b,
        array|string|null $c,
        array|false $d,
        array|string|null $e,
        array|string $f,
    ): string {
        takes_string($a);
        takes_string($b);
        takes_string($c);
        takes_string($d);
        $this->name = $e;
        return $f;
    }
}
"#;
    assert_eq!(type_mismatches(php, None).len(), 6);
    assert_eq!(type_mismatches(php, Some(true)).len(), 6);
}

/// A closure that may run after a guarded property is written again reads
/// it as declared; one that runs where it is written, or a readonly
/// property, keeps the guard.
#[test]
fn a_closure_that_may_run_later_forgets_a_guarded_writable_property() {
    let php = r#"<?php
declare(strict_types=1);
final class Holder { public ?string $value = 'abc'; }
final class Fixed { public function __construct(public readonly ?string $value) {} }
function takes_string(string $s): void {}
/** @param-later-invoked-callable $cb */
function later(callable $cb): void {}
function now(callable $cb): void {}
function test(Holder $holder, Fixed $fixed): void {
    if ($holder->value === null || $fixed->value === null) {
        return;
    }
    $a = function () use ($holder, $fixed): void {
        takes_string($holder->value);
        takes_string($fixed->value);
    };
    $b = fn () => takes_string($holder->value);
    later(fn () => takes_string($holder->value));
    now(fn () => takes_string($holder->value));
    (function () use ($holder): void { takes_string($holder->value); })();
    takes_string($holder->value);
}
"#;
    let lines: Vec<u32> = type_mismatches(php, Some(true))
        .iter()
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, vec![13, 16, 17], "got {lines:?}");
}

/// With nothing else in the value, there is no case in which it fits.
#[test]
fn a_value_that_can_only_be_empty_is_always_reported() {
    let php = r#"<?php
declare(strict_types=1);
function takes_string(string $s): void {}

/** @param null|false $empty */
function test($empty): void {
    takes_string(null);
    takes_string(false);
    takes_string($empty);
}
"#;
    let diags = type_mismatches(php, None);
    assert_eq!(diags.len(), 3, "got {diags:?}");
}

/// `bool` also holds `true`, which is not an empty value, so it is judged
/// like any other member.
#[test]
fn a_bool_member_is_not_an_empty_one() {
    let php = r#"<?php
declare(strict_types=1);
function takes_string(string $s): void {}

function test(string|bool $a): void {
    takes_string($a);
}
"#;
    let diags = type_mismatches(php, None);
    assert_eq!(diags.len(), 1, "got {diags:?}");
}

/// A value passed where the parameter takes the empty member too is fine
/// on that count, whichever way the setting points.
#[test]
fn the_failing_member_is_the_one_judged_not_every_empty_one() {
    let php = r#"<?php
declare(strict_types=1);
function takes_nullable(?string $s): void {}

function test(string|false|null $a): void {
    takes_nullable($a);
}
function test_two(?array $b): void {
    takes_nullable($b);
}
"#;
    let diags = type_mismatches(php, None);
    assert_eq!(diags.len(), 1, "got {diags:?}");
    assert!(
        message_text(&diags[0].message).contains("?array"),
        "{diags:?}"
    );
}

#[test]
fn no_diagnostic_when_is_int_guard_narrows_nullable() {
    let php = r#"<?php
function takes_int(int $i): void {}

function test(?int $val): void {
    if ($val === null) {
        return;
    }
    takes_int($val);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Null check with early return should narrow ?int to int, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_null_init_foreach_untyped_array_is_null_guard() {
    // Issue #252: untyped foreach iterable must still seed the loop
    // value as mixed so `$x = $value` after `$x = null` is not a no-op,
    // and `if (is_null($x)) return;` can strip null before the call.
    let php = r#"<?php
function non_nullable(int $y): void {}

function x($array): void {
    $x = null;

    foreach ($array as $value) {
        $x = $value;
    }

    if (is_null($x)) {
        return;
    }

    non_nullable($x);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "untyped foreach + is_null early return should not leave $x as null, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_null_init_foreach_typed_array_is_null_guard() {
    let php = r#"<?php
function non_nullable(int $y): void {}

function x(array $array): void {
    $x = null;

    foreach ($array as $value) {
        $x = $value;
    }

    if (is_null($x)) {
        return;
    }

    non_nullable($x);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "typed array foreach + is_null early return control case failed, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_foreach_value_with_unknown_element_type_after_null_init() {
    // Nothing settles the element type of an `IteratorAggregate` whose
    // `getIterator()` returns a plain `\Iterator`, and inside the loop the
    // variable holds an element, not the `null` written before the loop.
    let php = r#"<?php
class Product {}
function useProduct(Product $p): void {}
function useProducts(Product $a, Product $b): void {}

class Coll implements \IteratorAggregate {
    public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}

function run(): void {
    $item = null;
    foreach (new Coll() as $item) {
        useProduct($item);
    }

    $a = null;
    $b = null;
    foreach (new Coll() as [$a, $b]) {
        useProducts($a, $b);
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "an element of unknown type is not the pre-loop null, got: {diags:?}"
    );
}

// ─── Foreach variable reassignment should not leak into RHS ─────────────────

#[test]
fn no_diagnostic_for_dim_write_to_foreach_value_variable() {
    // The foreach rebinds $step to a fresh element every iteration, so
    // the `$step['fo'] = ...` write at the bottom of the body is dead
    // state by the time the next iteration starts.  When it leaked
    // through the back-edge the `is_string()` guard could no longer
    // narrow the ternary's true arm to string.
    let php = r#"<?php
function takes_string(string $s): void {}

function normalize(mixed $steps): void {
    if (is_array($steps)) {
        foreach ($steps as $step) {
            if (!is_array($step)) {
                throw new \RuntimeException('not array');
            }
            $raw = isset($step['fo']) && is_string($step['fo']) ? $step['fo'] : '{}';
            takes_string($raw);
            $step['fo'] = [1, 2];
        }
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A dim-write to the foreach value variable must not leak into the \
         next iteration's binding, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_constant_written_into_array_in_loop() {
    // A constant writes the same value on every pass of the loop, so the
    // array keeps the literal instead of widening it to `int`.
    let php = r#"<?php
final class Graph {
    private const int WHITE = 0;
    private const int GRAY = 1;
    private const int BLACK = 2;

    /** @param array<int, self::WHITE|self::GRAY|self::BLACK> $labels */
    private static function check(array $labels): void {}

    /** @param list<int> $nodes */
    public static function hasCycle(array $nodes): void {
        $labels = [];
        foreach ($nodes as $node) {
            $labels[$node] = self::WHITE;
        }
        self::check($labels);
        $pushed = [];
        foreach ($nodes as $node) {
            $pushed[] = self::GRAY;
            array_push($pushed, self::BLACK);
        }
        self::check($pushed);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A constant written in a loop should keep its literal, got: {diags:?}"
    );
}

#[test]
fn flags_counter_written_into_array_in_loop() {
    // A value computed from the previous pass changes on every pass, so
    // the array only knows its base type.
    let php = r#"<?php
/** @param array<int, 0|1|2> $labels */
function check(array $labels): void {}

/** @param list<int> $nodes */
function build(array $nodes): void {
    $labels = [];
    $state = 0;
    foreach ($nodes as $node) {
        $labels[$node] = $state;
        $state = $state + 1;
    }
    check($labels);
}
"#;
    let diags = collect(php);
    assert_eq!(type_error_count(&diags), 1, "got: {diags:?}");
}

#[test]
fn no_diagnostic_for_foreach_var_reassigned_in_body() {
    // When $type is the foreach key (string), and then reassigned to
    // BackedEnum::from($type), the $type argument inside from() should
    // still resolve as string (the foreach key type), not as the
    // reassigned DeviationType.
    let php = r#"<?php
enum DeviationType: string {
    case Unknown = 'unknown';
    case Missing = 'missing';
}

class Foo {
    /** @var array<string, string> */
    private static array $regexes = [];

    public static function test(string $message): void {
        foreach (self::$regexes as $type => $regex) {
            if (preg_match($regex, $message, $matches)) {
                $type = DeviationType::from($type);
            }
        }
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Foreach key $type should be string when passed to from(), not DeviationType: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_foreach_over_extends_subclass_with_scalar_element() {
    // When iterating over a subclass that extends a generic collection
    // with scalar type args (e.g. `IntCollection extends Collection<int, int>`),
    // the foreach element type should be the concrete scalar, not the raw
    // template parameter name.
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 * @implements \ArrayAccess<TKey, TValue>
 */
class Collection implements \ArrayAccess {
    /** @return TValue */
    public function offsetGet(mixed $offset): mixed {}
    public function offsetExists(mixed $offset): bool {}
    public function offsetSet(mixed $offset, mixed $value): void {}
    public function offsetUnset(mixed $offset): void {}
}

/** @extends Collection<int, int> */
final class IntCollection extends Collection {}

function test(): void {
    $ids = new IntCollection();
    foreach ($ids as $id) {
        array_key_exists($id, [1 => 'a']);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Foreach element over @extends Collection<int, int> should be int, not TValue: {diags:?}"
    );
}

// ─── Additional positive tests: clear type mismatches ───────────────────────

#[test]
fn flags_float_passed_to_int_under_strict_types() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function test(): void {
    $f = 1.5;
    takes_int($f);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for float passed to int under strict_types=1, got: {diags:?}"
    );
}

#[test]
fn no_strict_types_allows_float_passed_to_int() {
    // Outside declare(strict_types=1), PHP coerces (truncates) a float
    // argument passed where int is expected instead of raising a
    // TypeError, so there is nothing to flag.
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    $f = 1.5;
    takes_int($f);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Without strict_types, float passed to int should be allowed, got: {diags:?}"
    );
}

/// The scalars PHP converts to a scalar parameter outside `strict_types`.
const SCALAR_COERCIONS: &str = r#"
function label(string $s): void {}
function count_it(int $i): void {}
function ratio(float $f): void {}
function flag(bool $b): void {}

/** @param int<0, 255> $byte */
function test(string $haystack, bool $b, int $byte, float $f, string $s): void {
    label(false);
    label($b);
    label(strpos($haystack, 'x'));
    label($byte);
    label(ord($haystack));
    count_it(true);
    count_it($b);
    ratio(false);
    ratio($b);
    flag(0);
    flag($f);
    flag('yes');
    flag($s);
}
"#;

#[test]
fn no_strict_types_allows_scalar_coercions() {
    let php = format!("<?php\n{SCALAR_COERCIONS}");
    let diags = collect_with_full_stubs(&php);
    assert!(
        !has_type_error(&diags),
        "Without strict_types, PHP coerces these scalars, got: {diags:?}"
    );
}

#[test]
fn strict_types_flags_scalar_coercions() {
    let php = format!("<?php\ndeclare(strict_types=1);\n{SCALAR_COERCIONS}");
    let diags = collect_with_full_stubs(&php);
    assert_eq!(
        type_error_count(&diags),
        13,
        "Under strict_types=1 every coercion is a TypeError, got: {diags:?}"
    );
}

#[test]
fn no_strict_types_flags_non_numeric_string_passed_to_int() {
    // A non-numeric string is the one scalar PHP refuses for `int` and
    // `float` even outside strict_types.
    let php = r#"<?php
function count_it(int $i): void {}
function ratio(float $f): void {}

function test(string $s): void {
    count_it('abc');
    ratio($s);
}
"#;
    let diags = collect(php);
    assert_eq!(
        type_error_count(&diags),
        2,
        "Non-numeric strings are still rejected by int and float, got: {diags:?}"
    );
}

// ─── int / int reaching an int parameter ────────────────────────────────────

/// `int / int` is `int|float`, but the float half only turns up when the
/// division does not come out even, which is a property of the values and
/// not of the operands' types.  Enforcing the whole union would flag every
/// `$total / $count` handed to an `int` parameter, so the union the
/// operator produces is benevolent and one branch fitting is enough.
#[test]
fn strict_types_allows_int_division_passed_to_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function test(int $total, int $count): void {
    takes_int($total / $count);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "int/int passed to an int parameter should be allowed under strict_types, got: {diags:?}"
    );
}

/// The same through a variable, since the marker has to survive being
/// stored in the scope and read back out.
#[test]
fn strict_types_allows_int_division_through_a_variable() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function test(int $total, int $count): void {
    $per = $total / $count;
    takes_int($per);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "An int/int result held in a variable should reach an int parameter, got: {diags:?}"
    );
}

/// …and through `/=`, which infers its result the same way.
#[test]
fn strict_types_allows_int_division_assignment_operator() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function test(int $total, int $count): void {
    $total /= $count;
    takes_int($total);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "An int/int result built with /= should reach an int parameter, got: {diags:?}"
    );
}

/// The benevolence belongs to the division operator, not to unions at
/// large.  A declared `int|float` still has to satisfy the parameter with
/// every member, which is what keeps the union rule worth having.
#[test]
fn strict_types_flags_declared_int_float_union_passed_to_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

/** @param int|float $v */
function test($v): void {
    takes_int($v);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A declared int|float passed to an int parameter should be flagged, got: {diags:?}"
    );
}

/// A division whose operand is *already* `int|float` inherits that union
/// rather than inventing one, so it stays strict.
#[test]
fn strict_types_flags_division_of_an_int_float_union_passed_to_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

/** @param int|float $v */
function test($v, int $count): void {
    takes_int($v / $count);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Dividing a declared int|float should stay strict, got: {diags:?}"
    );
}

// ─── int ** int reaching an int parameter ───────────────────────────────────

/// `int ** int` is `int|float`, since PHP promotes the result to a float
/// on overflow (`2 ** 64`) or a negative exponent (`2 ** -1`) — a property
/// of the values rather than of the operands' types, so the union is
/// benevolent the same way `int / int` is.
#[test]
fn strict_types_allows_int_exponentiation_passed_to_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function test(int $base, int $exp): void {
    takes_int($base ** $exp);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "int**int passed to an int parameter should be allowed under strict_types, got: {diags:?}"
    );
}

/// …and through `**=`, which infers its result the same way.
#[test]
fn strict_types_allows_int_exponentiation_assignment_operator() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function test(int $base, int $exp): void {
    $base **= $exp;
    takes_int($base);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "An int**int result built with **= should reach an int parameter, got: {diags:?}"
    );
}

/// An exponentiation whose operand is *already* `int|float` inherits that
/// union rather than inventing one, so it stays strict.
#[test]
fn strict_types_flags_exponentiation_of_an_int_float_union_passed_to_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

/** @param int|float $v */
function test($v, int $exp): void {
    takes_int($v ** $exp);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Exponentiating a declared int|float should stay strict, got: {diags:?}"
    );
}

#[test]
fn flags_string_passed_to_bool() {
    let php = r#"<?php declare(strict_types=1);
function takes_bool(bool $x): void {}

function test(): void {
    $s = "hello";
    takes_bool($s);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for string passed to bool, got: {diags:?}"
    );
}

#[test]
fn flags_only_wrong_argument_not_correct_ones() {
    let php = r#"<?php
function takes_three(int $a, string $b, int $c): void {}

function test(): void {
    $arr = [1, 2];
    takes_three(1, $arr, 3);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for array passed as string param, got: {diags:?}"
    );
    // Should flag exactly one argument (the second one)
    let type_errors: Vec<_> = diags
        .iter()
        .filter(|d| {
            d.code
                == Some(tower_lsp_server::gen_lsp_types::Code::String(
                    "type_mismatch_argument".to_string(),
                ))
        })
        .collect();
    assert_eq!(
        type_errors.len(),
        1,
        "Expected exactly 1 type error (for arg 2), got {}: {type_errors:?}",
        type_errors.len()
    );
}

#[test]
fn flags_class_passed_to_unrelated_class() {
    let php = r#"<?php
class Dog {}
class Cat {}

function takes_cat(Cat $c): void {}

function test(): void {
    $d = new Dog();
    takes_cat($d);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for Dog passed to Cat, got: {diags:?}"
    );
}

#[test]
fn flags_null_passed_to_non_nullable() {
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    takes_int(null);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Expected a type error for null passed to int, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_conditionable_when_with_bool() {
    // Laravel's Conditionable::when() has
    // @param (Closure($this): TWhenParameter)|TWhenParameter|null $value
    // When called with a bool, TWhenParameter should resolve to bool
    // (Direct mode), not to null (from the missing $default arg).
    let php = r#"<?php
trait Conditionable {
    /**
     * @template TWhenParameter
     * @template TWhenReturnType
     * @param (\Closure($this): TWhenParameter)|TWhenParameter|null $value
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $callback
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $default
     * @return $this|TWhenReturnType
     */
    public function when($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }
}

class Builder {
    use Conditionable;
}

function test(): void {
    $b = new Builder();
    $b->when(true, function (Builder $q): void {});
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag bool passed to when() with Conditionable template, got: {diags:?}"
    );
}

#[test]
fn conditionable_value_is_not_checked_against_its_own_truthy_half() {
    let php = r#"<?php
trait Conditionable {
    /**
     * @template TWhenParameter
     * @template TWhenReturnType
     * @param (\Closure($this): TWhenParameter)|TWhenParameter|null $value
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $callback
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $default
     * @return $this|TWhenReturnType
     */
    public function when($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }

    /**
     * @template TUnlessParameter
     * @template TUnlessReturnType
     * @param (\Closure($this): TUnlessParameter)|TUnlessParameter|null $value
     * @param (callable($this, TUnlessParameter): TUnlessReturnType)|null $callback
     * @param (callable($this, TUnlessParameter): TUnlessReturnType)|null $default
     * @return $this|TUnlessReturnType
     */
    public function unless($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }
}

class Builder {
    use Conditionable;
}

function test(Builder $query, bool $onlyLuxury, ?string $name): void {
    $query->when($onlyLuxury, function (Builder $q): void {});
    $query->when($name, fn (Builder $q, string $name) => $q);
    $query->unless($onlyLuxury, function (Builder $q): void {});
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "when()/unless() must check $value against the binding it made, not a half of it: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[cfg(feature = "laravel")]
#[test]
fn conditionable_callbacks_only_see_the_value_half_that_runs_them() {
    let php = r#"<?php
trait Conditionable {
    /**
     * @template TWhenParameter
     * @template TWhenReturnType
     * @param (\Closure($this): TWhenParameter)|TWhenParameter|null $value
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $callback
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $default
     * @return $this|TWhenReturnType
     */
    public function when($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }

    /**
     * @template TUnlessParameter
     * @template TUnlessReturnType
     * @param (\Closure($this): TUnlessParameter)|TUnlessParameter|null $value
     * @param (callable($this, TUnlessParameter): TUnlessReturnType)|null $callback
     * @param (callable($this, TUnlessParameter): TUnlessReturnType)|null $default
     * @return $this|TUnlessReturnType
     */
    public function unless($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }
}

class Builder {
    use Conditionable;
    public function where(string $column, mixed $value): static { return $this; }
}

class Job {}

/** @param ?string $jobClass */
function test(Builder $query, ?string $jobClass, ?Job $job): void {
    $query->when(
        $jobClass,
        fn (Builder $query, string $jobClass) => $query->where('x', $jobClass),
        fn (Builder $query) => $query->where('x', null),
    );
    $query->unless($job, fn (Builder $query, null $job) => $query, fn (Builder $query, Job $job) => $query);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "when() hands its callback the truthy value and unless() the falsy one: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn conditionable_callback_still_rejects_the_wrong_value_type() {
    let php = r#"<?php
trait Conditionable {
    /**
     * @template TWhenParameter
     * @template TWhenReturnType
     * @param (\Closure($this): TWhenParameter)|TWhenParameter|null $value
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $callback
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $default
     * @return $this|TWhenReturnType
     */
    public function when($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }
}

class Builder {
    use Conditionable;
}

function test(Builder $query, ?string $name): void {
    $query->when($name, fn (Builder $query, int $name) => $query, fn (Builder $query) => $query);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A callback typed for a value when() never passes must still be flagged: {diags:?}"
    );
}

#[cfg(feature = "laravel")]
#[test]
fn conditionable_default_callback_rejects_the_wrong_value_type() {
    let php = r#"<?php
trait Conditionable {
    /**
     * @template TWhenParameter
     * @template TWhenReturnType
     * @param (\Closure($this): TWhenParameter)|TWhenParameter|null $value
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $callback
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $default
     * @return $this|TWhenReturnType
     */
    public function when($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }
}

class Builder {
    use Conditionable;
}

class Job {}

function test(Builder $query, ?Job $job): void {
    $query->when($job, fn (Builder $query) => $query, fn (Builder $query, Job $job) => $query);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A default callback typed for the value's truthy half must be flagged: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_conditionable_when_with_integer_and_callback_param() {
    let php = r#"<?php
trait Conditionable {
    /**
     * @template TWhenParameter
     * @template TWhenReturnType
     * @param (\Closure($this): TWhenParameter)|TWhenParameter|null $value
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $callback
     * @param (callable($this, TWhenParameter): TWhenReturnType)|null $default
     * @return $this|TWhenReturnType
     */
    public function when($value = null, ?callable $callback = null, ?callable $default = null) {
        return $this;
    }
}

class Request {
    public function integer(string $key): int {
        return 1;
    }
}

class Builder {
    use Conditionable;

    public function whereHas(string $relation, callable $callback): self {
        return $this;
    }

    public function whereKey(int $id): self {
        return $this;
    }
}

function test(Request $request, Builder $builder): void {
    $builder->when(
        $request->integer('root_ancestor_id'),
        fn (Builder $q, int $id) => $q->whereHas('rootAncestor', fn (Builder $q) => $q->whereKey($id)),
    );
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag int passed to when() with callback param template, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_template_null_default_no_overwrite() {
    // When a template param is resolved from one binding, a later
    // binding with a missing arg and null default should not
    // overwrite the already-resolved value.
    let php = r#"<?php
class Container {
    /**
     * @template T
     * @param T $value
     * @param T $fallback
     * @return T
     */
    public function coalesce($value, $fallback = null) {
        return $value ?? $fallback;
    }
}

function takes_string(string $x): void {}

function test(): void {
    $c = new Container();
    $result = $c->coalesce("hello");
    takes_string($result);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not overwrite resolved template with null default from missing arg, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_function_level_template_param() {
    // Functions like throw_unless have @template TValue with
    // @param TValue $condition.  The template should be substituted
    // with the concrete arg type so the param type is no longer
    // the raw template name.
    let php = r#"<?php
/**
 * @template TValue
 * @param TValue $condition
 * @return TValue
 */
function throw_unless($condition, $exception = 'RuntimeException') {
    return $condition;
}

class Feature {}

function test(): void {
    $feature = new Feature();
    throw_unless($feature, new \Exception('Missing'));
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Feature passed to function-level @template TValue param, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_string_template_unwrapping() {
    // assertInstanceOf has @template ExpectedType of object with
    // @param class-string<ExpectedType> $expected.  When the arg
    // is class-string<Foo>, ExpectedType should resolve to Foo
    // (not class-string<Foo>), avoiding class-string<class-string<Foo>>.
    let php = r#"<?php
class Assert {
    /**
     * @template ExpectedType of object
     * @param class-string<ExpectedType> $expected
     */
    public static function assertInstanceOf(string $expected, mixed $actual): void {}
}

class Service {}

function test(): void {
    /** @var class-string<Service> $class */
    $class = Service::class;
    Assert::assertInstanceOf($class, new Service());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag class-string<Service> passed to class-string<ExpectedType>, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_unresolved_template_safety_net() {
    // When template substitution cannot fire (e.g. no arg text
    // available, or bindings missing), the raw template name
    // leaks into the param type.  The safety net recognises
    // short non-namespace names that can't be loaded as classes
    // and suppresses the diagnostic.
    let php = r#"<?php
/**
 * @template T
 * @param T $value
 * @return T
 */
function identity($value) { return $value; }

class Foo {}

function test(): void {
    identity(new Foo());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag when template param is unresolved, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_function_template_with_class_string_param() {
    // A function with @template T and @param class-string<T> $class
    // should not double-wrap class-string when the arg is Foo::class.
    let php = r#"<?php
/**
 * @template T of object
 * @param class-string<T> $class
 * @return T
 */
function make(string $class): object { return new $class(); }

class MyService {}

function test(): void {
    make(MyService::class);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag MyService::class passed to class-string<T>, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_template_resolved_through_method_chain() {
    // When the first argument to assertSame is a method chain like
    // `new Decimal($x)->toFixed(2)`, the template ExpectedType should
    // resolve to the return type of `toFixed()` (string), not to
    // the base class `Decimal`.
    let php = r#"<?php
class Decimal {
    public function __construct(string $value) {}
    public function toFixed(int $places = 0): string { return '0'; }
    public function mul(int $qty): self { return $this; }
}

class Assert {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual): void {}
}

function test(): void {
    Assert::assertSame(new Decimal('1.5')->toFixed(2), '1.50');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string vs Decimal when chain resolves to string, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_template_resolved_through_enum_property_access() {
    // When the first argument to assertSame is `MyEnum::Case->value`,
    // the template should resolve to the backing type (int|string),
    // not to the enum class itself.
    let php = r#"<?php
enum Country: string {
    case DK = 'dk';
    case SE = 'se';
}

class Assert {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual): void {}
}

function test(): void {
    Assert::assertSame(Country::DK->value, 'dk');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string vs enum when ->value resolves to backing type, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_template_resolved_through_enum_method_call() {
    // SizeUnit::g->translation($country, $qty) should resolve the
    // template to the return type of translation(), not to SizeUnit.
    let php = r#"<?php
enum SizeUnit: string {
    case g = 'g';
    case ml = 'ml';

    public function translation(string $country, int $qty): string {
        return $this->value;
    }
}

class Assert {
    /**
     * @template ExpectedType
     * @param ExpectedType $expected
     */
    final public static function assertSame(mixed $expected, mixed $actual): void {}
}

function test(): void {
    Assert::assertSame(SizeUnit::g->translation('dk', 1), 'g');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string vs SizeUnit when method chain resolves to string, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_template_via_method_return_type() {
    // When a method returns a generic class (e.g. HasMany<Translation, Tag>),
    // and we call a method on that result whose parameter is typed with a
    // class-level template parameter (@param TRelatedModel $model), the type
    // checker must substitute the template with the concrete type from the
    // return type annotation.  Without this, we get a false positive:
    // "expects TRelatedModel, got Translation".
    let php = r#"<?php
/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {
    /** @param TRelatedModel $model */
    public function save($model): void {}
}

class Translation {}
class Tag {
    /** @return HasMany<Translation, Tag> */
    public function translations(): HasMany { return new HasMany(); }
}

function test(): void {
    $tag = new Tag();
    $translation = new Translation();
    $tag->translations()->save($translation);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Translation passed to HasMany<Translation, Tag>::save(), got: {diags:?}"
    );
}

#[test]
fn flags_wrong_type_for_class_template_via_method_return_type() {
    // Companion to the no-false-positive test above: when the wrong type
    // is passed to a generic method resolved through a return type
    // annotation, the diagnostic should still fire.
    let php = r#"<?php
/**
 * @template TRelatedModel
 * @template TDeclaringModel
 */
class HasMany {
    /** @param TRelatedModel $model */
    public function save($model): void {}
}

class Translation {}
class Comment {}
class Tag {
    /** @return HasMany<Translation, Tag> */
    public function translations(): HasMany { return new HasMany(); }
}

function test(): void {
    $tag = new Tag();
    $comment = new Comment();
    $tag->translations()->save($comment);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Should flag Comment passed to HasMany<Translation, Tag>::save() which expects Translation"
    );
}

#[test]
fn no_false_positive_for_class_template_via_static_method_return_type() {
    // Like the class-template parameter test above, but the value flows
    // through a static method return type.
    let php = r#"<?php
/**
 * @template T
 */
class Repository {
    /** @param T $entity */
    public function persist($entity): void {}
}

class User {}

class RepositoryFactory {
    /** @return Repository<User> */
    public static function userRepo(): Repository { return new Repository(); }
}

function test(): void {
    $user = new User();
    RepositoryFactory::userRepo()->persist($user);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag User passed to Repository<User>::persist() via static return, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_template_via_function_return_type() {
    // When a standalone function returns a generic class, calling a method
    // on its result should substitute the class-level template parameters.
    let php = r#"<?php
/**
 * @template TItem
 */
class Collection {
    /** @param TItem $item */
    public function add($item): void {}
}

class Product {}

/** @return Collection<Product> */
function getProducts(): Collection { return new Collection(); }

function test(): void {
    $product = new Product();
    getProducts()->add($product);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Product passed to Collection<Product>::add() via function return, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_template_two_params_via_return_type() {
    // When a return type carries multiple template arguments, all should
    // be substituted correctly in parameter types.
    let php = r#"<?php
/**
 * @template TKey
 * @template TValue
 */
class TypedMap {
    /** @param TKey $key */
    public function hasKey($key): bool { return false; }
    /** @param TValue $value */
    public function addValue($value): void {}
}

class Label {}

class Registry {
    /** @return TypedMap<string, Label> */
    public function labels(): TypedMap { return new TypedMap(); }
}

function test(): void {
    $reg = new Registry();
    $reg->labels()->hasKey('foo');
    $reg->labels()->addValue(new Label());
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string/Label passed to TypedMap<string, Label> methods, got: {diags:?}"
    );
}

// ── Unresolved template params resolved to bounds/mixed ─────────────

#[test]
fn no_false_positive_for_new_generic_class_without_annotation() {
    // When a generic class is instantiated without a generic annotation
    // (e.g. `new Collection()`), unbound template params should resolve
    // to their declared upper bound or `mixed`, not leak as raw names.
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection {
    /** @param TValue $item */
    public function add($item): void {}

    /** @param TKey $key */
    public function get($key): void {}
}

function test(): void {
    $items = new Collection();
    $items->add('hello');
    $items->get(42);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string/int passed to unbound TValue/TKey params on new Collection(), got: {diags:?}"
    );
}

// ── Generic type-argument mismatches at call sites ──────────────────

#[test]
fn diagnostic_for_mismatched_generic_type_argument() {
    // `Box<string>` (inferred from the constructor argument) is not a
    // `Box<int>`, and the nominal `Box` <: `Box` fallback must not
    // rescue it.  `strict_types` because without it a `string` type
    // argument is still a candidate for PHP's int coercion.
    let php = r#"<?php
declare(strict_types=1);

/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

/** @param Box<int> $box */
function takesIntBox(Box $box): void {}

takesIntBox(new Box(1));
takesIntBox(new Box('x'));
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "Expected exactly one type error for Box<string> where Box<int> is required, got: {msgs:?}"
    );
    assert!(
        msgs[0].contains("Box<int>") && msgs[0].contains("Box<string>"),
        "Message should name both generic types, got: {msgs:?}"
    );
}

#[test]
fn diagnostic_for_generic_type_argument_outside_template_bound() {
    // `@template T of HasName` makes `NamedBox<AnonymousUser>` an
    // incompatible argument where `NamedBox<User>` is required.
    let php = r#"<?php
interface HasName {
    public function name(): string;
}

final class User implements HasName {
    public function name(): string { return 'user'; }
}

final class AnonymousUser {}

/** @template T of HasName */
final class NamedBox {
    /** @param T $value */
    public function __construct(public object $value) {}
}

/** @param NamedBox<User> $box */
function takesNamedBox(NamedBox $box): void {}

takesNamedBox(new NamedBox(new User()));
takesNamedBox(new NamedBox(new AnonymousUser()));
"#;
    // The constructor call that binds `T` to `AnonymousUser` is reported
    // too, since the bound is what its argument has to satisfy.
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs,
        [
            "Argument 1 ($box) expects NamedBox<User>, got NamedBox<AnonymousUser>",
            "Argument 1 ($value) expects HasName, got AnonymousUser",
        ],
    );
}

#[test]
fn no_diagnostic_for_template_bound_from_closure_parameter_type() {
    // A template named only in a callable's parameter list is bound by the
    // closure's own parameter type, so a closure accepting less than the
    // template's bound fits.
    let php = r#"<?php
final class DataContext {}
final class User { public string $name = ''; }

/** @template TData as array|object */
final class DataColumn {
    /** @param (callable(TData, DataContext): string)|null $content */
    public function __construct(string $property, ?callable $content = null) {}
}

/**
 * @template T of object
 * @param callable(T, DataContext): string $content
 */
function column(callable $content): void {}

new DataColumn('status', content: static fn(User $user) => $user->name);
new DataColumn('status', static fn(User $user) => $user->name);
column(fn(User $user) => $user->name);
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A closure parameter binds the template, got: {diags:?}"
    );
}

#[test]
fn diagnostic_for_closure_parameter_type_outside_template_bound() {
    // The closure still binds the template, but the binding has to satisfy
    // the bound.
    let php = r#"<?php
final class DataContext {}

/** @template TData as array|object */
final class DataColumn {
    /** @param (callable(TData, DataContext): string)|null $content */
    public function __construct(string $property, ?callable $content = null) {}
}

/**
 * @template T of object
 * @param callable(T, DataContext): string $content
 */
function column(callable $content): void {}

new DataColumn('status', static fn(int $id): string => 'x');
column(fn(int $id): string => 'x');
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(msgs.len(), 2, "got: {msgs:?}");
}

#[test]
fn no_diagnostic_for_covariant_generic_type_argument() {
    // A narrower type argument still satisfies the wider one.
    let php = r#"<?php
class Animal {}
class Cat extends Animal {}

/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

/** @param Box<Animal> $box */
function takesAnimalBox(Box $box): void {}

takesAnimalBox(new Box(new Cat()));
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Box<Cat> should satisfy Box<Animal>, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_generic_argument_with_unknown_type_argument() {
    // An unparameterised `Box` says nothing about its type argument,
    // so it must not be reported against `Box<int>`.
    let php = r#"<?php
/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

/** @param Box<int> $box */
function takesIntBox(Box $box): void {}

/** @param Box $box */
function forward(Box $box): void {
    takesIntBox($box);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A bare Box must stay silent against Box<int>, got: {diags:?}"
    );
}

#[test]
fn diagnostic_for_mismatched_generic_type_argument_without_strict_types() {
    // A type argument is not a coercion site: PHP converts a `string`
    // passed to an `int` parameter, but never the `T` inside a `Box<T>`
    // handed over whole.  So the mismatch is reported whether or not the
    // file declared `strict_types`.
    let php = r#"<?php
/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

/** @param Box<int> $box */
function takesIntBox(Box $box): void {}

function f(): void {
    /** @var Box<string> $box */
    $box = new Box('x');
    takesIntBox($box);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "Expected exactly one type error for Box<string> where Box<int> is required, got: {msgs:?}"
    );
    assert!(
        msgs[0].contains("Box<int>") && msgs[0].contains("Box<string>"),
        "Message should name both generic types, got: {msgs:?}"
    );
}

#[test]
fn diagnostic_for_mismatched_generic_type_argument_in_both_directions() {
    // The coercion leniency ran both ways without `strict_types`, so an
    // `int` type argument reaching a `string` one has to be reported too.
    let php = r#"<?php
/** @template T */
final class Box {
    /** @param T $value */
    public function __construct(public mixed $value) {}
}

/** @param Box<string> $box */
function takesStringBox(Box $box): void {}

takesStringBox(new Box(1));
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "Expected exactly one type error for Box<int> where Box<string> is required, got: {msgs:?}"
    );
}

#[test]
fn no_diagnostic_for_template_bound_from_two_generic_parameters() {
    // `T` is bound at two sites, so it is what both arguments have in
    // common — neither may be measured against the other's type.
    let php = r#"<?php
declare(strict_types=1);

/** @template-covariant T */
interface Wrap {}

/** @return Wrap<int> */
function wrapInt(): Wrap {}

/** @return Wrap<string> */
function wrapString(): Wrap {}

/**
 * @template T
 * @param Wrap<T> $first
 * @param Wrap<T> $second
 */
function combine(Wrap $first, Wrap $second): void {}

combine(wrapInt(), wrapString());
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A multi-bound template must not measure one argument against another, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_for_template_bound_from_two_array_parameters() {
    // `T[]` at two binding sites makes `T` the union of both arguments'
    // element types, so `[1, 2]` must not be measured against the
    // `string` taken from its sibling.
    let php = r#"<?php
declare(strict_types=1);

/**
 * @template T
 * @param T[] $first
 * @param T[] $second
 */
function combine(array $first, array $second): void {}

combine([1, 2], ['a', 'b']);

/**
 * @template T
 * @param array<T> $first
 * @param array<T> $second
 */
function combineWrapped(array $first, array $second): void {}

combineWrapped([1, 2], ['a', 'b']);
combineWrapped([], ['a', 'b']);
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A template bound from two array parameters must union both element types, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_method_level_template_unbound() {
    // Method-level @template params that cannot be bound from call-site
    // arguments should resolve to their upper bound or `mixed`.
    let php = r#"<?php
/**
 * @template TKey of array-key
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
    public function reduce(callable $callback, $initial = null): mixed { return null; }
}

class Decimal {
    public function __construct(string $v) {}
    public function add(Decimal $other): Decimal { return $this; }
}

function takes_decimal(Decimal $d): void {}

function test(): void {
    $items = new Collection();
    $total = $items->reduce(function (Decimal $carry): Decimal {
        return $carry;
    }, new Decimal('0.00'));
    takes_decimal($total);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Decimal passed to Decimal when reduce return type has unbound TReduceReturnType, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_function_level_template_unbound_return() {
    // Function-level @template params that cannot be bound from
    // call-site arguments should resolve to their upper bound or
    // `mixed`, not leak as raw names into the return type.
    let php = r#"<?php
/**
 * @template TReduceReturnType
 * @return TReduceReturnType
 */
function reduce_result() { return null; }

function takes_int(int $x): void {}

function test(): void {
    $result = reduce_result();
    takes_int($result);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag mixed passed to int when function template is unbound, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_collect_helper_without_args() {
    // The `collect()` helper returns `Collection<TKey, TValue>` where
    // TKey and TValue are function-level templates bound via the $value
    // param.  When called with no args, all templates should resolve to
    // their bounds (array-key / mixed).
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 * @param iterable<TKey, TValue>|null $value
 * @return Collection<TKey, TValue>
 */
function make_collection($value = []) { return new Collection(); }

/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection {
    /** @param TValue $item */
    public function add($item): void {}
}

function test(): void {
    $items = make_collection();
    $items->add('hello');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string passed to mixed (unbound TValue) on make_collection() result, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_static_method_template_with_closure_arg() {
    // Static method with @template TClosure of Closure and @param TClosure.
    // When a closure literal is passed, the template should be substituted
    // with Closure (the bound) if direct resolution fails.
    let php = r#"<?php
class Matcher {
    /**
     * @template TClosure of \Closure
     * @param TClosure $closure
     */
    public static function on($closure): void {}
}

function test(): void {
    Matcher::on(fn(array $query): bool => true);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Closure passed to TClosure (bound is Closure), got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_foreach_key_reassigned_with_return_in_body() {
    // Reproduces the real-world PurchaseFileDeviationMessage pattern:
    // foreach key $type is string, reassigned to DeviationType::from($type)
    // inside an if block that also has a return statement. The $type argument
    // inside from() must resolve to string (the foreach key type), not
    // DeviationType (the reassigned type from the prescan).
    let php = r#"<?php
enum DeviationType: string {
    case Unknown = 'unknown';
    case MissingItem = 'missing';
    case UnorderedItem = 'unordered';
}

class PurchaseFileDeviationMessage
{
    /** @var array<string, string> */
    private static array $unknownProductRegexes = [];

    public static function fromMessage(string $message): self
    {
        foreach (self::$unknownProductRegexes as $type => $regex) {
            if (preg_match($regex, $message, $matches)) {
                $type = DeviationType::from($type);

                if (array_key_exists('LineId', $matches)) {
                    $lineId = (int)$matches['LineId'];
                }

                return new self();
            }
        }

        return new self();
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Foreach key $type should be string when passed to from(), not DeviationType. Got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_interface_template_params_without_implements_generics() {
    // When a class implements a generic interface but provides no
    // @implements generics, the interface's template params should be
    // substituted with their declared bounds (or mixed) instead of
    // leaking as raw names like TKey / TValue into inherited methods.
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
interface BaseDataContract {
    /**
     * @param array<TKey, TValue> $items
     */
    public static function collect(mixed $items): mixed;
}

abstract class Data implements BaseDataContract {
    public static function collect(mixed $items): mixed {
        return $items;
    }
}

final class RunningBonus extends Data {
    public function __construct(public readonly float $points) {}
}

function test(): void {
    RunningBonus::collect([new \stdClass()]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag array<int, stdClass> passed to array<TKey, TValue> — interface template params should resolve to bounds, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_interface_template_through_intermediate_parent() {
    // Same as above but with an extra level of inheritance: the interface
    // template params must not leak through Data into RunningBonus.
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
interface GenericContract {
    /**
     * @param TValue $item
     */
    public function add(mixed $item): void;
}

abstract class AbstractData implements GenericContract {
    public function add(mixed $item): void {}
}

class MiddleLayer extends AbstractData {}

final class ConcreteItem extends MiddleLayer {}

function test(): void {
    $item = new ConcreteItem();
    $item->add('hello');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag string passed to mixed (TValue resolved to bound) through intermediate parent, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_inherited_method_with_generic_return_type() {
    // When a parent class has a method returning a generic class and
    // a child class inherits it, calling a method on the return value
    // must substitute the template params from the parent's annotation.
    let php = r#"<?php
/**
 * @template T
 */
class Container {
    /** @param T $item */
    public function store($item): void {}
}

class Product {}

class BaseService {
    /** @return Container<Product> */
    public function getContainer(): Container { return new Container(); }
}

class ChildService extends BaseService {}

function test(): void {
    $child = new ChildService();
    $product = new Product();
    $child->getContainer()->store($product);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Product passed to Container<Product>::store() via inherited method, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_nullable_generic_return_type() {
    // When a method returns `?Container<Product>` (nullable generic),
    // null-safe chaining or a guarded call should still resolve the
    // template params correctly.
    let php = r#"<?php
/**
 * @template T
 */
class Wrapper {
    /** @param T $item */
    public function wrap($item): void {}
}

class Widget {}

class Factory {
    /** @return Wrapper<Widget>|null */
    public function maybeCreate(): ?Wrapper { return new Wrapper(); }
}

function test(): void {
    $factory = new Factory();
    $w = $factory->maybeCreate();
    if ($w !== null) {
        $widget = new Widget();
        $w->wrap($widget);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Widget passed to Wrapper<Widget>::wrap() from nullable return, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_trait_method_with_generic_return_type() {
    // When a trait provides a method returning a generic class and
    // a class uses that trait, the generic return type must be
    // resolved correctly on the using class.
    let php = r#"<?php
/**
 * @template T
 */
class Bag {
    /** @param T $item */
    public function put($item): void {}
}

class Fruit {}

trait HasBag {
    /** @return Bag<Fruit> */
    public function getBag(): Bag { return new Bag(); }
}

class Basket {
    use HasBag;
}

function test(): void {
    $basket = new Basket();
    $fruit = new Fruit();
    $basket->getBag()->put($fruit);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Fruit passed to Bag<Fruit>::put() via trait method, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_class_string_variable_passed_as_string() {
    let php = r#"<?php
class Pen {}
class Container {
    /**
     * @template T
     * @param class-string<T>|null $abstract
     * @return ($abstract is class-string<T> ? T : static)
     */
    public function make(?string $abstract = null): mixed {
        return new static();
    }
}
class Demo {
    public function run(): void {
        $container = new Container();
        $cls = Pen::class;
        $pen = $container->make($cls);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag class-string variable passed to ?string param, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_unresolved_class_template_in_constructor() {
    let php = r#"<?php
/**
 * @template T
 */
class Box {
    /** @var T */
    public $value;

    /** @param T $value */
    public function __construct(mixed $value = null) { $this->value = $value; }
}

class Gift {}

class Context {
    /** @var Box<Gift> */
    public $chest;

    public function __construct() { $this->chest = new Box(new Gift()); }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Should not flag Gift passed to unresolved @template T param in constructor, got: {diags:?}"
    );
}

// ─── No false positive: closure passed to nullable callable parameter ────────

#[test]
fn no_false_positive_array_filter_closure_callback() {
    let php = r#"<?php
function array_filter(array $array, ?callable $callback = null, int $mode = 0): array {}

class Pen {
    public function color(): string { return 'blue'; }
}

function test(): void {
    /** @var list<Pen> $pens */
    $pens = [];
    $filtered = array_filter($pens, fn(Pen $p) => $p->color() === 'blue');
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Should not flag array_filter callback as wrong type, got: {msgs:?}"
    );
}

// ─── No false positive: FQN-resolved Closure vs callable ────────────────────

/// When argument types are FQN-resolved (e.g. `\Closure` instead of
/// `Closure`), the subtype check `\Closure <: callable` must still hold.
#[test]
fn no_false_positive_fqn_closure_subtype_of_callable() {
    let php = r#"<?php
function takes_callable(callable $fn): void {}

function test(): void {
    takes_callable(fn() => 42);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Should not flag arrow function passed to callable param, got: {msgs:?}"
    );
}

/// Closure passed to `callable|null` union (docblock-style nullable).
#[test]
fn no_false_positive_closure_to_callable_or_null_union() {
    let php = r#"<?php
/**
 * @param callable|null $callback
 */
function maybe_call(callable|null $callback = null): void {}

function test(): void {
    maybe_call(fn() => true);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Should not flag closure passed to callable|null param, got: {msgs:?}"
    );
}

/// When the return type of the outermost method call is an unresolvable
/// class (not in the project), the resolver must not fall through and report
/// the type of the *argument* passed into that method instead.
#[test]
fn no_false_positive_for_nested_call_with_unresolvable_return_type() {
    use crate::common::create_psr4_workspace;

    let files = vec![
        (
            "src/ArtifactList.php",
            r#"<?php
namespace App;

/** @implements \Iterator<int, mixed> */
class ArtifactList implements \Iterator {
    public function current(): mixed { return null; }
    public function key(): int { return 0; }
    public function next(): void {}
    public function rewind(): void {}
    public function valid(): bool { return false; }
}
"#,
        ),
        (
            "src/Source.php",
            r#"<?php
namespace App;

class Source {
    public function getClasses(): ArtifactList {
        return new ArtifactList();
    }
}
"#,
        ),
        (
            "src/ClassNode.php",
            r#"<?php
namespace App;

class ClassNode {
    /** @param \PDepend\Source\AST\ASTClass $node */
    public function __construct(\PDepend\Source\AST\ASTClass $node) {}
}
"#,
        ),
        (
            "src/TestCase.php",
            r#"<?php
namespace App;

use PDepend\Source\AST\ASTNode;

class TestCase {
    private function parseTestCaseSource(): Source {
        return new Source();
    }

    /** @return \PDepend\Source\AST\ASTNode */
    private function getNodeForCallingTestCase(\Iterator $nodes): ASTNode {
        /** @var ASTNode */
        return $nodes->current();
    }

    protected function getClass(): ClassNode {
        return new ClassNode(
            $this->getNodeForCallingTestCase(
                $this->parseTestCaseSource()->getClasses()
            )
        );
    }
}
"#,
        ),
    ];

    let composer = r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#;
    let (backend, dir) = create_psr4_workspace(composer, &files);
    let uri = crate::common::file_uri(&dir.path().join("src/TestCase.php"));
    let content = files[3].1;
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(&uri, content, &mut diags);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    // The argument to ClassNode::__construct is the return value of
    // getNodeForCallingTestCase which returns ASTNode.  The diagnostic
    // must NOT say "got ArtifactList" (the type of the argument passed
    // *into* getNodeForCallingTestCase).
    for msg in &msgs {
        assert!(
            !msg.contains("ArtifactList"),
            "Nested call resolved to inner argument type instead of outermost return type: {msg}"
        );
    }
}

// ─── parent::__construct() with @extends generics ───────────────────────────

#[test]
fn no_false_positive_parent_construct_with_extends_generics() {
    let php = r#"<?php
/**
 * @template T of object
 */
class ItemResult {
    /** @param ?T $item */
    public function __construct(private readonly ?object $item) {}
}

/**
 * @extends ItemResult<BonusCashItem>
 */
final class BonusCashItemResult extends ItemResult {
    public function __construct(?BonusCashItem $credited) {
        parent::__construct($credited);
    }
}

class BonusCashItem {}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Expected no type errors for parent::__construct with @extends generics, got: {msgs:?}"
    );
}

// ─── Array access on bare `array` returns mixed ─────────────────────────────

#[test]
fn no_false_positive_array_access_on_bare_array() {
    let php = r#"<?php
function foo(array $params = []): void {
    $authToken = $params['authToken'] ?? null;
    if (!$authToken || !is_string($authToken)) {
        throw new \Exception('missing');
    }
    bar($authToken);
}
function bar(string $s): void {}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Expected no type errors for array access on bare array, got: {msgs:?}"
    );
}

/// When a file imports a namespaced class under the same short name as a
/// global class (e.g. `use App\Exceptions\Exception;`), the class_loader's
/// use-map shadows the global `\Exception` during hierarchy walks.  This
/// must not produce a false positive when the imported class ultimately
/// extends the global class that implements the expected interface.
#[test]
fn no_false_positive_when_use_map_shadows_global_parent() {
    let php = r#"<?php
namespace App\Http;

use App\Exceptions\MyException;
use Throwable;

function report(Throwable $e): void {}

function test(): void {
    report(new MyException('oops'));
}
"#;

    let backend = create_test_backend();
    let exception_php = r#"<?php
namespace App\Exceptions;

use Exception as NativeException;

class MyException extends NativeException {}
"#;
    backend.update_ast("file:///app/Exceptions/MyException.php", exception_php);
    backend.update_ast("file:///test.php", php);

    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    let msgs = messages_with_code(&out, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Should not flag Exception subclass as incompatible with Throwable, got: {msgs:?}"
    );
}

/// A global function typed with `\context`, which exists only via `class_alias()`.
const ALIASED_GLOBAL_PARAM_PHP: &str = r#"<?php
class_alias(Core\context::class, 'context');

function is_enrolled(context $context): bool { return true; }
"#;

/// Argument diagnostics for `php`, with an unrelated `App\context` also indexed.
fn collect_against_aliased_global_param(php: &str) -> Vec<String> {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///core/context.php",
        "<?php\nnamespace Core;\n\nabstract class context {}\nfinal class course_context extends context {}\n",
    );
    backend.update_ast("file:///lib/accesslib.php", ALIASED_GLOBAL_PARAM_PHP);
    backend.update_ast(
        "file:///app/context.php",
        "<?php\nnamespace App;\n\nfinal class context {}\n",
    );
    backend.update_ast("file:///test.php", php);

    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    messages_with_code(&out, "type_mismatch_argument")
}

#[test]
fn caller_import_does_not_rename_a_global_parameter_type() {
    let msgs = collect_against_aliased_global_param(
        r#"<?php
namespace App\Service;

use App\context;

function check(): bool {
    return is_enrolled(new \Core\course_context()) && new context() instanceof context;
}
"#,
    );
    assert!(
        msgs.is_empty(),
        "`context` in `is_enrolled()` was written in the global namespace, so \
         the caller's `use App\\context;` has no say in what it names: {msgs:?}"
    );
}

#[test]
fn caller_namespace_does_not_rename_a_global_parameter_type() {
    let msgs = collect_against_aliased_global_param(
        r#"<?php
namespace App;

function check(): bool {
    return is_enrolled(new \Core\course_context());
}
"#,
    );
    assert!(
        msgs.is_empty(),
        "`context` in `is_enrolled()` is the global name, not `App\\context` \
         just because the call sits in namespace `App`: {msgs:?}"
    );
}

#[test]
fn flags_imported_class_passed_to_a_same_named_global_parameter_type() {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib/accesslib.php",
        r#"<?php
abstract class context {}

function is_enrolled(context $context): bool { return true; }
"#,
    );
    backend.update_ast(
        "file:///app/context.php",
        "<?php\nnamespace App;\n\nfinal class context {}\n",
    );
    let php = r#"<?php
namespace App\Service;

use App\context;

function check(): bool {
    return is_enrolled(new context());
}
"#;
    backend.update_ast("file:///test.php", php);

    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    let msgs = messages_with_code(&out, "type_mismatch_argument");
    assert!(
        msgs.iter()
            .any(|m| m.contains("expects context") && m.contains("got App\\context")),
        "`App\\context` does not extend the global `context`: {msgs:?}"
    );
}

/// Argument diagnostics for `php` against a real global `context` and an `App\context`.
fn collect_against_global_context(php: &str) -> Vec<String> {
    let backend = create_test_backend();
    backend.update_ast(
        "file:///lib/accesslib.php",
        r#"<?php
class context {}

function get_ctx(): context { return new context(); }

function takes(context $c): bool { return true; }
"#,
    );
    backend.update_ast(
        "file:///app/context.php",
        "<?php\nnamespace App;\n\nfinal class context {}\n",
    );
    backend.update_ast("file:///test.php", php);

    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    messages_with_code(&out, "type_mismatch_argument")
}

#[test]
fn caller_import_does_not_rename_a_global_return_type() {
    let msgs = collect_against_global_context(
        r#"<?php
namespace App\Service;

use App\context;

function run(): bool {
    return takes(get_ctx()) && new context() instanceof context;
}
"#,
    );
    assert!(
        msgs.is_empty(),
        "`get_ctx()` returns the global `context` whatever the caller \
         imports: {msgs:?}"
    );
}

#[test]
fn native_parameter_hint_keeps_the_class_its_import_names() {
    let msgs = collect_against_global_context(
        r#"<?php
namespace App\Service;

use App\context;

function wants_app(context $c): bool { return true; }

class Svc {
    public function run(context $native): bool {
        return wants_app($native);
    }
}

function run_fn(context $native): bool {
    $closure = fn(context $inner): bool => wants_app($inner);
    return wants_app($native) && $closure($native);
}
"#,
    );
    assert!(
        msgs.is_empty(),
        "`context $native` means `App\\context` in a file that imports it, \
         even with a global `context` in the project: {msgs:?}"
    );
}

#[test]
fn flags_native_parameter_hint_passed_to_a_same_named_global_parameter_type() {
    let msgs = collect_against_global_context(
        r#"<?php
namespace App\Service;

use App\context;

class Svc {
    public function run(context $native): bool {
        return takes($native);
    }
}
"#,
    );
    assert!(
        msgs.iter()
            .any(|m| m.contains("expects context") && m.contains("got App\\context")),
        "`$native` is an `App\\context`, which the global `context` \
         parameter does not accept: {msgs:?}"
    );
}

// ─── Bare array (Array(mixed)) passed to typed array parameter ──────────────

#[test]
fn no_false_positive_bare_array_from_method_call_to_typed_array_param() {
    let php = r#"<?php
class ORM {
    /** @return array */
    public function getByQuery(string $class, string $query): array { return []; }
}

class Controller {
    /** @param array<Item> $items */
    public function process(array $items): void {}

    public function test(ORM $orm): void {
        $items = $orm->getByQuery('Item', 'SELECT * FROM items');
        $this->process($items);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Should not flag bare array from method return as incompatible with typed array param, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_property_narrowed_via_instanceof() {
    let php = r#"<?php
interface MockInterface {
    public function shouldReceive(string $name): self;
}

class EpaymentService {
    public function annul(): bool { return true; }
}

interface Unrelated {}

class TestCase {
    private EpaymentService $service;

    protected function mockMethod(MockInterface $mock, string $method): void {}

    public function test(): void {
        if ($this->service instanceof MockInterface) {
            $this->mockMethod($this->service, 'annul');
        }
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Property narrowed via instanceof should be accepted as MockInterface, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_two_level_property_narrowed_via_instanceof() {
    // The declared class of a two-level path must survive the check the
    // same way a one-level path's does, so the value stays both types.
    let php = r#"<?php
interface MockInterface {
    public function shouldReceive(string $name): self;
}

class EpaymentService {
    public function annul(): bool { return true; }
}

class Holder {
    public EpaymentService $service;
}

class TestCase {
    private Holder $holder;

    protected function mockMethod(MockInterface $mock, string $method): void {}

    protected function realMethod(EpaymentService $service): void {}

    public function test(): void {
        if ($this->holder->service instanceof MockInterface) {
            $x = $this->holder->service;
            $this->mockMethod($x, 'annul');
            $this->realMethod($x);
        }
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "A two-level property narrowed via instanceof keeps its declared class, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_call_narrowed_via_instanceof() {
    // The check is written on the call itself, and the argument repeats
    // that call verbatim.  Both spellings share a narrowing key, so the
    // argument is measured against the narrowed type rather than the
    // method's declared return type.
    let php = r#"<?php
interface MockInterface {
    public function shouldReceive(string $name): self;
}

class EpaymentService {
    public function annul(): bool { return true; }
}

class TestCase {
    protected function service(): EpaymentService {}

    protected function mockMethod(MockInterface $mock, string $method): void {}

    protected function realMethod(EpaymentService $service): void {}

    public function test(): void {
        if ($this->service() instanceof MockInterface) {
            $this->mockMethod($this->service(), 'annul');
            $this->realMethod($this->service());
        }
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Call narrowed via instanceof should be accepted as MockInterface, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_compound_and_instanceof_narrowing() {
    // `$x instanceof Aye && $x instanceof Bee` proves both at once, so
    // `$x` is `Aye&Bee`.  Joining the two as `Aye|Bee` instead judged
    // the value against `Bee` as well and rejected it.
    let php = r#"<?php
interface Aye { public function a(): void; }
interface Bee { public function b(): void; }

function wantsAye(Aye $x): void {}

function test(object $thing): void {
    if ($thing instanceof Aye && $thing instanceof Bee) {
        wantsAye($thing);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "A subject proven to be both classes should satisfy either one, got: {msgs:?}"
    );
}

#[test]
fn compound_or_instanceof_narrowing_stays_a_union() {
    // The `||` counterpart proves only that the value is one of the two,
    // so passing it where just one is accepted must still be reported.
    let php = r#"<?php
interface Aye { public function a(): void; }
interface Bee { public function b(): void; }

function wantsAye(Aye $x): void {}

function test(object $thing): void {
    if ($thing instanceof Aye || $thing instanceof Bee) {
        wantsAye($thing);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "An `||`-narrowed subject is still a union, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_property_narrowed_by_compound_and_instanceof() {
    // The property-path re-walk reaches the same "both hold" conclusion
    // for `$this->prop` as the forward walker does for a local.
    let php = r#"<?php
interface Aye { public function a(): void; }
interface Bee { public function b(): void; }

class Base {
    public function base(): void {}
}

class Holder {
    private Base $thing;

    private function wantsAye(Aye $x): void {}

    public function test(): void {
        if ($this->thing instanceof Aye && $this->thing instanceof Bee) {
            $this->wantsAye($this->thing);
        }
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "A property proven to be both classes should satisfy either one, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_asserted_mock_intersection() {
    // `assert($x instanceof MockInterface)` on a value already typed as
    // an unrelated concrete class proves it is both at once, exactly as
    // the `if`-based form does.
    let php = r#"<?php
interface MockInterface {
    public function shouldReceive(string $name): self;
}

class EpaymentService {
    public function annul(): bool { return true; }
}

class TestCase {
    protected function service(): EpaymentService {}

    protected function mockMethod(MockInterface $mock, string $method): void {}

    protected function realMethod(EpaymentService $service): void {}

    public function test(): void {
        $service = $this->service();
        assert($service instanceof MockInterface);
        $this->mockMethod($service, 'annul');
        $this->realMethod($service);
    }
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "An asserted mock satisfies both its class and the asserted interface, got: {msgs:?}"
    );
}

// ─── Literal string matching literal type in union ──────────────────────────

#[test]
fn no_false_positive_for_string_literal_matching_literal_type() {
    let php = r#"<?php
/** @param 'asc'|'desc' $direction */
function orderBy(string $column, string $direction): void {}

function test(): void {
    orderBy('id', 'desc');
    orderBy('name', 'asc');
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "String literal 'desc' should match literal type 'desc' in union, got: {msgs:?}"
    );
}

#[test]
fn flags_wrong_string_literal_for_literal_type() {
    let php = r#"<?php
/** @param 'asc'|'desc' $direction */
function orderBy(string $column, string $direction): void {}

function test(): void {
    orderBy('id', 'invalid');
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "String literal 'invalid' should NOT match 'asc'|'desc', got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_ternary_with_string_literal_branches() {
    let php = r#"<?php
/** @param 'asc'|'desc' $direction */
function orderBy(string $column, string $direction): void {}

function test(bool $flag): void {
    orderBy('id', $flag ? 'asc' : 'desc');
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Ternary with literal branches should match 'asc'|'desc' (issue #180), got: {msgs:?}"
    );
}

#[test]
fn canonical_resolver_covers_compound_and_signed_literal_expressions() {
    let php = r#"<?php
/** @param 'asc'|'desc' $direction */
function orderBy(string $direction): void {}
/** @param -3 $value */
function takesNegative(int $value): void {}

function test(bool $flag): void {
    orderBy(match ($flag) {
        true => 'asc',
        false => 'desc',
    });
    orderBy('asc' ?? 'desc');
    orderBy(($flag ? 'asc' : 'desc'));
    takesNegative(-3);
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Canonical expression resolution should cover match, coalesce, parentheses, and signed literals: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_int_literal_matching_literal_type() {
    let php = r#"<?php
/** @param 1|2|3 $mode */
function setMode(int $mode): void {}

function test(): void {
    setMode(2);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Integer literal 2 should match literal type 2 in union, got: {msgs:?}"
    );
}

#[test]
fn flags_wrong_int_literal_for_literal_type() {
    let php = r#"<?php
/** @param 1|2|3 $mode */
function setMode(int $mode): void {}

function test(): void {
    setMode(99);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Integer literal 99 should NOT match 1|2|3, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_float_literal_matching_literal_type() {
    let php = r#"<?php
/** @param 1.5|2.5|3.5 $rate */
function setRate(float $rate): void {}

function test(): void {
    setRate(2.5);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Float literal 2.5 should match literal type 2.5 in union, got: {msgs:?}"
    );
}

#[test]
fn flags_wrong_float_literal_for_literal_type() {
    let php = r#"<?php
/** @param 1.5|2.5|3.5 $rate */
function setRate(float $rate): void {}

function test(): void {
    setRate(9.9);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Float literal 9.9 should NOT match 1.5|2.5|3.5, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_non_decimal_int_literals_matching_int_param() {
    // Hex, binary, octal, and underscore-separated integer literals are
    // resolved to their canonical parsed value, so they still satisfy an `int`
    // parameter (their raw source text would not parse back into a number).
    let php = r#"<?php
function takes_int(int $x): void {}

function test(): void {
    takes_int(0xFF);
    takes_int(0b1010);
    takes_int(1_000);
    takes_int(0o17);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Non-decimal int literals should match int param, got: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_false_positive_for_hex_literal_matching_decimal_literal_union() {
    // `0x2` is value 2, which is a member of the decimal literal union.
    let php = r#"<?php
/** @param 1|2|3 $mode */
function setMode(int $mode): void {}

function test(): void {
    setMode(0x2);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Hex literal 0x2 should match decimal literal 2 in union, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_binary_and_octal_literals_matching_decimal_literal_union() {
    let php = r#"<?php
/** @param 2|8|10 $mode */
function setMode(int $mode): void {}

function test(): void {
    setMode(0b10);
    setMode(0o10);
    setMode(1_0);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Binary, octal, and underscored int literals should match decimal literal unions, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_scientific_float_literal_matching_decimal_literal_union() {
    let php = r#"<?php
/** @param 1000.0|2000.0 $value */
function setValue(float $value): void {}

function test(): void {
    setValue(1e3);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Scientific float literal 1e3 should match decimal literal 1000.0 in union, got: {msgs:?}"
    );
}
#[test]
fn no_false_positive_for_single_quoted_string_matching_double_quoted_literal_union() {
    let php = r#"<?php
/** @param "select"|"from"|"join" $type */
function addBinding(array $bindings, string $type): void {}

function test(): void {
    addBinding([], 'select');
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Single-quoted string literal should match double-quoted literal union member, got: {msgs:?}"
    );
}

// ─── A ternary inside the object of a property access ──────────────────────

/// A ternary built into the value a property is read off narrows its
/// branches as it does anywhere else: `$resolved` in the truthy branch is
/// the string `realpath()` returned, also when the whole expression is
/// wrapped for `?->` or `->`.
#[test]
fn a_ternary_in_the_object_of_a_property_access_narrows_its_branches() {
    let php = r#"<?php
declare(strict_types=1);

final class Doc
{
    public string $text = '';
}

final class Registry
{
    public function get(string $path): ?Doc
    {
        return null;
    }

    public function sure(string $path): Doc
    {
        return new Doc();
    }
}

final class Reader
{
    public function __construct(private readonly Registry $buffers) {}

    public function nullsafe(string $path): ?string
    {
        return ($this->buffers->get($path) ?? $this->buffers->get(($resolved = \realpath($path)) ? $resolved : $path))?->text;
    }

    public function plain(string $path): string
    {
        return $this->buffers->sure(($resolved = \realpath($path)) ? $resolved : $path)->text;
    }
}
"#;
    // The full pipeline, with the stubs that type `realpath()`: the
    // branch narrowing is recorded by the forward walk it runs.
    let diags = collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        php,
        Backend::collect_slow_diagnostics,
    );
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ─── array_map callback return type (#147) ──────────────────────────────────

#[test]
fn no_false_positive_for_array_map_with_scalar_return_type() {
    // array_map(fn(Item): string => ..., $items) should produce
    // list<string>, not list<Item>.  The callback's return type
    // determines the output element type.
    let php = r#"<?php
class Item {
    public function __construct(public string $id) {}
}

/** @param list<string> $ids */
function takesStrings(array $ids): void {}

/** @param list<Item> $items */
function run(array $items): void {
    takesStrings(array_map(fn(Item $item): string => $item->id, $items));
}
"#;
    let diags = collect_with_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "array_map with scalar return type should infer list<string>, got: {msgs:?}"
    );
}

#[test]
fn no_false_positive_for_array_map_inferred_return_type() {
    // array_map(fn($item) => $item->id, $items) — no explicit return
    // type hint.  The LSP should infer the return type from the body
    // expression: $item->id is string, so the result is list<string>.
    let php = r#"<?php
class Item {
    public function __construct(public string $id) {}
}

/** @param list<string> $ids */
function takesStrings(array $ids): void {}

/** @param list<Item> $items */
function run(array $items): void {
    takesStrings(array_map(fn($item) => $item->id, $items));
}
"#;
    let diags = collect_with_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "array_map should infer return type from body expression, got: {msgs:?}"
    );
}

// ─── strict_types=1 detection ───────────────────────────────────────────────

#[test]
fn strict_types_flags_int_passed_to_string() {
    let php = r#"<?php
declare(strict_types=1);

function takes_string(string $s): void {}

function test(): void {
    $x = 42;
    takes_string($x);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Under strict_types=1, int passed to string should be flagged, got: {diags:?}"
    );
}

#[test]
fn no_strict_types_allows_int_passed_to_string() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(): void {
    $x = 42;
    takes_string($x);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Without strict_types, int passed to string should be allowed, got: {msgs:?}"
    );
}

#[test]
fn strict_types_allows_int_passed_to_float() {
    // int → float is the one exception under strict_types=1
    let php = r#"<?php
declare(strict_types=1);

function takes_float(float $f): void {}

function test(): void {
    $x = 42;
    takes_float($x);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Under strict_types=1, int passed to float should still be allowed, got: {msgs:?}"
    );
}

#[test]
fn strict_types_flags_numeric_string_to_int() {
    let php = r#"<?php
declare(strict_types=1);

/** @param numeric-string $v */
function takes_numeric(string $v): void {}

function test(): void {
    takes_int(42);
}

function takes_int(int $n): void {}

function test2(): void {
    $x = '42';
    takes_int($x);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Under strict_types=1, string passed to int should be flagged even if numeric, got: {diags:?}"
    );
}

#[test]
fn strict_types_does_not_affect_concatenation() {
    // strict_types only affects scalar type declarations (function params,
    // return types, property assignments).  String concatenation with `.`
    // always coerces implicitly regardless of strict_types.
    let php = r#"<?php
declare(strict_types=1);

function test(): void {
    $x = 42;
    $s = 'count: ' . $x;
    echo $s;
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "Concatenation should not be affected by strict_types, got: {msgs:?}"
    );
}

#[test]
fn strict_types_flags_int_literal_passed_to_string_param() {
    // Even an integer literal (not just a variable) should be flagged
    // under strict_types=1 when passed to a string parameter.
    let php = r#"<?php
declare(strict_types=1);

function takes_string(string $s): void {}

function test(): void {
    takes_string(42);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Under strict_types=1, int literal 42 passed to string param should be flagged, got: {diags:?}"
    );
}

#[test]
fn strict_types_flags_float_passed_to_string() {
    let php = r#"<?php
declare(strict_types=1);

function takes_string(string $s): void {}

function test(): void {
    $x = 3.14;
    takes_string($x);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Under strict_types=1, float passed to string should be flagged, got: {diags:?}"
    );
}

#[test]
fn no_strict_types_allows_float_passed_to_string() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(): void {
    takes_string(1.0);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Without strict_types, float passed to string should be allowed, got: {diags:?}"
    );
}

#[test]
fn no_strict_types_allows_numeric_string_literal_to_int() {
    let php = r#"<?php
function takes_int(int $n): void {}

function test(): void {
    takes_int('42');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Without strict_types, numeric string literal passed to int should be allowed, got: {diags:?}"
    );
}

#[test]
fn strict_types_flags_numeric_string_literal_to_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $n): void {}

function test(): void {
    takes_int('42');
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Under strict_types=1, numeric string literal passed to int should be flagged, got: {diags:?}"
    );
}

#[test]
fn int_range_rejects_float_literal() {
    let php = r#"<?php
/** @param int<0, max> $micros */
function takes_range($micros): void {}

function test(): void {
    takes_range(1.0);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "Float literal should not satisfy int range parameter, got: {diags:?}"
    );
}

#[test]
fn int_range_accepts_hex_integer_literal() {
    let php = r#"<?php
/** @param int<0, 32> $value */
function takes_range($value): void {}

function test(): void {
    takes_range(0x10);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Hex integer literal within range should be allowed, got: {diags:?}"
    );
}

#[test]
fn int_range_accepts_binary_octal_and_underscored_integer_literals() {
    let php = r#"<?php
/** @param int<0, 32> $value */
function takes_range($value): void {}

function test(): void {
    takes_range(0b10000);
    takes_range(0o20);
    takes_range(1_6);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Binary, octal, and underscored integer literals within range should be allowed, got: {diags:?}"
    );
}

#[test]
fn string_literal_argument_ignores_quote_style() {
    // A double-quoted argument literal must match a single-quoted docblock
    // literal (and vice versa) when their unquoted contents are identical.
    let php = r#"<?php
/** @param 'asc'|'desc' $direction */
function order_by(string $column, string $direction): void {}

function test(): void {
    order_by('id', "desc");
    order_by('id', 'desc');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "String literal argument should match docblock literal regardless of quote style, got: {diags:?}"
    );
}

#[test]
fn string_literal_argument_still_flags_wrong_value() {
    // Normalising quote style must not swallow genuinely mismatched values.
    let php = r#"<?php
/** @param 'asc'|'desc' $direction */
function order_by(string $column, string $direction): void {}

function test(): void {
    order_by('id', "nope");
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A string literal outside the allowed set should still be flagged, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_string_indexed_assignment() {
    // When a string variable is modified via bracket-index assignment
    // (`$str[0] = 'z'`), the variable should remain a `string` — it
    // must NOT be widened to `array<int, string>`.
    // See: https://github.com/PHPantom-dev/phpantom_lsp/issues/207
    let php = r#"<?php
function test(): void {
    $x = "abc";
    $x[0] = "z";
    echo bin2hex($x);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "String indexed assignment should preserve string type, got: {diags:?}"
    );
}

#[test]
fn no_false_positive_for_ternary_with_array_access_branch() {
    // When a ternary expression has an array-access branch that resolves
    // to `mixed` (from `array<string, mixed>`), the resulting variable
    // type should be `mixed|null`, not just `null`.
    // See: https://github.com/PHPantom-dev/phpantom_lsp/issues/206
    let php = r#"<?php
function takes_string(string $s): void {}

/**
 * @param array<string, mixed> $body
 */
function myFunction(array $body): void {
    $statementHandle = true ? $body['statementHandle'] : null;

    takes_string($statementHandle);
}
"#;
    let diags = collect(php);
    // `$statementHandle` is `mixed|null`; `mixed` is a supertype of `string`,
    // so passing it to a `string` parameter should NOT be flagged.
    // The bug was that the ternary resolved to just `null`.
    assert!(
        !has_type_error(&diags),
        "Ternary with array access branch should resolve to mixed|null, not null: {diags:?}"
    );
}

// ─── Resource → object migrated handles (phpstorm-stubs) ─────────────────────

#[test]
fn no_diagnostic_for_finfo_handle_after_false_check() {
    // finfo_open() returns `finfo|false` on PHP 8.1+ (via a
    // `#[LanguageLevelTypeAware]` attribute), even though its `@return`
    // docblock still says the legacy `resource|false`. After narrowing away
    // `false`, the handle is a `finfo`, which finfo_file()/finfo_close()
    // accept. No `type_mismatch_argument` should fire.
    let php = r#"<?php
function check_finfo(): void
{
    $finfo = finfo_open(FILEINFO_MIME_TYPE);
    if ($finfo === false) {
        throw new RuntimeException('finfo_open failed');
    }

    finfo_file($finfo, __FILE__);
    finfo_close($finfo);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "finfo handle should resolve to finfo, not resource|false: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_diagnostic_for_pgsql_result_handle_after_false_check() {
    // pg_query() returns `PgSql\Result|false` on PHP 8.1+; pg_fetch_assoc()
    // and pg_free_result() expect `PgSql\Result`. Chained handle migration.
    let php = r#"<?php
function check_pgsql(): void
{
    $connection = pg_connect('host=localhost dbname=test');
    if ($connection === false) {
        throw new RuntimeException('pg_connect failed');
    }

    $result = pg_query($connection, 'select 1');
    if ($result === false) {
        throw new RuntimeException('pg_query failed');
    }

    pg_fetch_assoc($result);
    pg_free_result($result);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "pg handles should resolve to their 8.1+ object types: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── int<0,max> passed to non-negative-int — no diagnostic (#170) ──────────

#[test]
fn no_diagnostic_for_int_range_passed_to_non_negative_int() {
    let php = r#"<?php
/**
 * @param non-negative-int $count
 */
function addCount(int $count): void {}

function test(array $items): void {
    /** @var int<0, max> $count */
    $count = 5;
    addCount($count);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "int<0,max> should be compatible with non-negative-int (issue #170): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── positive-int passed to non-negative-int — no diagnostic ───────────────

#[test]
fn no_diagnostic_for_positive_int_passed_to_non_negative_int() {
    let php = r#"<?php
/**
 * @param non-negative-int $count
 */
function addCount(int $count): void {}

/**
 * @param positive-int $n
 */
function test(int $n): void {
    addCount($n);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "positive-int should be compatible with non-negative-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── int<1,100> passed to non-negative-int — no diagnostic ─────────────────

#[test]
fn no_diagnostic_for_bounded_int_range_passed_to_non_negative_int() {
    let php = r#"<?php
/**
 * @param non-negative-int $count
 */
function addCount(int $count): void {}

function test(): void {
    /** @var int<1, 100> $count */
    $count = 50;
    addCount($count);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "int<1,100> should be compatible with non-negative-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Integer literals passed to named refined-int pseudo-types (B50) ───────

#[test]
fn no_diagnostic_for_int_literal_passed_to_non_negative_int() {
    let php = r#"<?php
/**
 * @param non-negative-int $count
 */
function takesNonNeg(int $count): void {}

function test(): void {
    takesNonNeg(1);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "literal 1 should satisfy non-negative-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_diagnostic_for_int_literal_passed_to_positive_int() {
    let php = r#"<?php
/**
 * @param positive-int $count
 */
function takesPositive(int $count): void {}

function test(): void {
    takesPositive(1);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "literal 1 should satisfy positive-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn type_error_for_zero_literal_passed_to_positive_int() {
    let php = r#"<?php
/**
 * @param positive-int $count
 */
function takesPositive(int $count): void {}

function test(): void {
    takesPositive(0);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "literal 0 should violate positive-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn type_error_for_negative_literal_passed_to_non_negative_int() {
    let php = r#"<?php
/**
 * @param non-negative-int $count
 */
function takesNonNeg(int $count): void {}

function test(): void {
    takesNonNeg(-1);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "literal -1 should violate non-negative-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_diagnostic_for_int_literal_passed_to_non_zero_int() {
    let php = r#"<?php
/**
 * @param non-zero-int $count
 */
function takesNonZero(int $count): void {}

function test(): void {
    takesNonZero(1);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "literal 1 should satisfy non-zero-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn type_error_for_zero_literal_passed_to_non_zero_int() {
    let php = r#"<?php
/**
 * @param non-zero-int $count
 */
function takesNonZero(int $count): void {}

function test(): void {
    takesNonZero(0);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "literal 0 should violate non-zero-int: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Issue #167: assignment in if-branch must not leak into elseif condition ─

#[test]
fn no_false_positive_for_var_reassigned_in_if_branch() {
    let php = r#"<?php
function normalizeBooleanString(string $value): bool
{
    if (mb_strtolower($value) === 't') {
        $value = true;
    } elseif (mb_strtolower($value) === 'f') {
        $value = false;
    }

    return (bool) $value;
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Assignment in if-branch must not affect elseif condition (issue #167): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Issue #173: iterator_to_array must return array, not iterator ──────────

#[test]
fn no_false_positive_for_iterator_to_array_with_class_element() {
    let php = r#"<?php
class Foo {}

function take_array(array $array): void {}

/** @param \Iterator<Foo> $iterator */
function make_array(\Iterator $iterator): array {
    return take_array(iterator_to_array($iterator));
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "iterator_to_array should return array, not Iterator (issue #173): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_false_positive_for_iterator_to_array_with_scalar_element() {
    let php = r#"<?php
function take_array(array $array): void {}

/** @param \Iterator<string> $iterator */
function make_array(\Iterator $iterator): array {
    return take_array(iterator_to_array($iterator));
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "iterator_to_array with scalar element should also return array: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Issue #165: strtr() with replace-pairs array — overloaded signature ────

#[test]
fn no_false_positive_for_strtr_with_array() {
    let php = r#"<?php
$result = strtr('Hello :name', [
    ':name' => 'Alex',
]);
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "strtr() with array replace_pairs should be valid (issue #165): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Issue #167 (variant): simpler reproduction without stubs ───────────────

#[test]
fn no_false_positive_for_var_reassigned_in_if_branch_simple() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(string $value): void
{
    if ($value === 't') {
        $value = true;
    } elseif ($value === 'f') {
        takes_string($value);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "After $value = $value[0], type should no longer be array|false (issue #169): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_false_positive_for_is_numeric_narrowed_string_param() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(mixed $value): void
{
    if (is_numeric($value)) {
        takes_string($value);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "is_numeric($value) should narrow to numeric-string|int|float, still valid for a string param: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_false_positive_for_is_a_allow_string_narrowed_array_key() {
    let php = r#"<?php
class Extension {}

/**
 * @param class-string<Extension> $className
 */
function takes_extension_class_string(string $className): void {}

/**
 * @param array{class: string} $config
 */
function activate(array $config): void
{
    if (!is_a($config['class'], Extension::class, true)) {
        throw new RuntimeException('not an Extension');
    }

    takes_extension_class_string($config['class']);
}
"#;
    // Use the slow pipeline so the forward-walked diagnostic scope cache
    // is active, matching real analysis where array-index narrowing keys
    // are recorded.
    let diags = collect_slow(php);
    assert!(
        !has_type_error(&diags),
        "is_a($config['class'], Extension::class, true) guard should narrow to class-string<Extension>: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Issue #166: @phpstan-type aliases must not trigger false positives ──────

#[test]
fn no_false_positive_for_phpstan_type_alias_to_array() {
    let php = r#"<?php
/**
 * @phpstan-type Payload = array{name: string, phone: string}
 */
final class Api {
    /** @var Payload */
    private array $payload;

    public function __construct() {
        $this->payload = ['name' => 'Alex', 'phone' => '123'];
    }

    public function submit(): array {
        return Sender::post('/lead', $this->payload);
    }
}

final class Sender {
    public static function post(string $url, ?array $postData = null): array {
        return [];
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "@phpstan-type Payload alias should be compatible with ?array (issue #166): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_false_positive_for_phpstan_type_alias_to_string_union() {
    let php = r#"<?php
/**
 * @phpstan-type Field = 'id'|'name'
 */
final class Filter {
    /**
     * @param Field $field
     */
    public function isDefined($field): bool {
        return property_exists($this, $field);
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "@phpstan-type Field alias should be compatible with string (issue #166): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Issue #169: reassign from own array offset must update type ────────────

#[test]
fn no_false_positive_after_reassign_from_array_offset() {
    let php = r#"<?php
function takes_string(string $s): void {}

function test(string $input): void
{
    /** @var list<string>|false $value */
    $value = ['a', 'b'];
    $value = $value[0];
    takes_string($value);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "After $value = $value[0], type should no longer be array|false (issue #169): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Narrower intersection passed to broader intersection — no diagnostic ───

#[test]
fn no_diagnostic_for_narrower_intersection_argument() {
    // A value typed with *more* intersection members satisfies a
    // parameter typed with a subset of those members. This is the
    // common Mockery pattern where `Mockery::mock()` returns
    // `TheClass&MockInterface&LegacyMockInterface` and is passed to a
    // parameter typed `TheClass&MockInterface`.
    let php = r#"<?php
interface AA {}
interface BB {}
interface CC {}

function takes(AA&BB $value): void {}

/**
 * @param AA&BB&CC $value
 */
function test(mixed $value): void {
    takes($value);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A narrower intersection (AA&BB&CC) must satisfy a broader one (AA&BB): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Framework testing mock() helper resolves to the mock intersection ──────

#[cfg(feature = "laravel")]
#[test]
fn testing_mock_helper_satisfies_array_and_typed_params() {
    // Laravel's `TestCase::mock()` is declared as returning a bare
    // `Mockery\MockInterface`, discarding the mocked class. The patch
    // makes it generic so `$this->mock(IRule::class)` resolves to
    // `MockInterface&IRule`, which then satisfies both an
    // `array<IRule>` element type and a plain `IRule` parameter. The
    // helper is inherited from a base class, matching the real
    // framework layout.
    let php = r#"<?php
namespace Mockery {
    interface LegacyMockInterface {}
    interface MockInterface extends LegacyMockInterface {}
}
namespace App {
    interface IRule { public function check(): bool; }

    class Consumer {
        /** @param array<IRule> $rules */
        public function __construct(array $rules) {}
    }

    class Needs {
        public function handle(IRule $rule): void {}
    }

    class TestBase {
        /**
         * @param string $abstract
         * @return \Mockery\MockInterface
         */
        protected function mock($abstract) {}
    }

    class ExampleTest extends TestBase {
        public function test(): void {
            $rule = $this->mock(IRule::class);
            new Consumer([$rule]);
            (new Needs())->handle($rule);
        }
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "a mock of IRule must satisfy array<IRule> and IRule parameters: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── String literal naming a function is a valid callable ───────────────────

#[test]
fn no_false_positive_string_literal_passed_to_callable_param() {
    // A string literal that names a function (e.g. 'trim', 'intval') is a
    // valid PHP callable and must not be flagged when passed to a
    // `callable` / `?callable` parameter.
    let php = r#"<?php
function apply(?callable $callback, array $items): array
{
    return $callback === null ? $items : array_map($callback, $items);
}

function test(array $items): void
{
    apply('intval', $items);
    apply('trim', $items);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A string literal naming a function must satisfy a ?callable parameter: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Conditional return through @mixin uses the mixin's template default ─────

#[test]
fn conditional_return_via_mixin_uses_template_default() {
    // `@mixin Req` where `Req` is `@template TAsync of bool = false` behaves
    // like `@mixin Req<false>`, so a conditional return keyed on `TAsync`
    // collapses to the then-branch. Without the default the merged method
    // loses the mixin origin and resolution falls to the else-branch,
    // producing a false argument type mismatch.
    let php = r#"<?php
/**
 * @template TAsync of bool = false
 */
class Req
{
    /**
     * @phpstan-return (TAsync is false ? \DateTime : \Exception)
     */
    public function get()
    {
        return new \DateTime();
    }
}

/**
 * @mixin Req
 */
class Fac {}

function takesDate(\DateTime $d): void {}

function test(Fac $f): void
{
    $response = $f->get();
    takesDate($response);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Conditional return through @mixin must resolve TAsync to its default (false): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[cfg(feature = "laravel")]
#[test]
fn conditional_return_on_generic_class_uses_template_default() {
    let php = r#"<?php
/**
 * @template TAsync of bool = false
 */
class PendingRequest
{
    /**
     * @return Response|PromiseInterface
     * @phpstan-return (TAsync is false ? Response : PromiseInterface)
     */
    public function get(string $url) {}
}

class Response {}
interface PromiseInterface {}

function takesResponse(Response $response): void {}
function takesPromise(PromiseInterface $promise): void {}

function test(PendingRequest $request): void
{
    $response = $request->get('/users');
    takesResponse($response);
}

/** @param PendingRequest<true> $request */
function testAsync(PendingRequest $request): void
{
    takesPromise($request->get('/users'));
}

/** @mixin PendingRequest */
class HttpFactory {}

/** @method static Response|PromiseInterface get(string $url) */
class HttpFacade
{
    protected static function getFacadeAccessor()
    {
        return HttpFactory::class;
    }
}

function testFacade(): void
{
    takesResponse(HttpFacade::get('/users'));
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A generic class's default template argument must decide its method's conditional return: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn an_array_function_argument_is_the_array_it_returns() {
    let php = r#"<?php
class Row {}
/**
 * @param mixed $items
 * @return ($items is array ? int : stdClass)
 */
function made($items): int|stdClass { return 1; }
/**
 * @template T
 * @param T $value
 * @return T
 */
function same($value) { return $value; }
function takesInt(int $value): void {}
function takesRow(Row $value): void {}
/** @param list<Row> $value */
function takesRows(array $value): void {}
/** @param list<Row> $rows */
function test(array $rows): void {
    takesInt(made(array_values($rows)));
    takesInt(made(array_merge($rows, $rows)));
    takesInt(made(array_filter($rows)));
    takesRows(same(array_values($rows)));
    takesRow(same(array_values($rows)));
    takesRow(same(array_pop($rows) ?? new Row()));
}
"#;
    let diags = collect(php);
    let lines: Vec<u32> = diags.iter().map(|diag| diag.range.start.line).collect();
    assert_eq!(lines, [23], "got: {diags:?}");
}

#[cfg(feature = "laravel")]
#[test]
fn selecting_a_non_default_template_argument_overrides_the_default() {
    let php = r#"<?php
/**
 * @template TAsync of bool = false
 */
class PendingRequest
{
    /**
     * @template T of bool = true
     * @param T $async
     * @return self<T>
     */
    public function async(bool $async = true) {}

    /**
     * @return Response|PromiseInterface
     * @phpstan-return (TAsync is false ? Response : PromiseInterface)
     */
    public function get(string $url) {}
}

class Response {}
interface PromiseInterface {}

function takesPromise(PromiseInterface $promise): void {}

function testDirect(PendingRequest $request): void
{
    takesPromise($request->async()->get('/users'));
}

/** @mixin PendingRequest */
class HttpFactory {}

/**
 * @method static PendingRequest async(bool $async = true)
 * @method static Response|PromiseInterface get(string $url)
 */
class HttpFacade
{
    protected static function getFacadeAccessor()
    {
        return HttpFactory::class;
    }
}

function testFactory(HttpFactory $factory): void
{
    takesPromise($factory->async()->get('/users'));
}

function testFacade(): void
{
    takesPromise(HttpFacade::async()->get('/users'));
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "An explicitly selected template argument must beat the declared default, through a mixin and a facade as well as directly: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[cfg(feature = "laravel")]
#[test]
fn a_facade_tag_that_drops_type_arguments_defers_to_the_concrete_return() {
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection
{
    /** @return TValue|null */
    public function first() {}
}

class Request {}
class Response {}

function takesResponse(Response $response): void {}

class Factory
{
    /** @return Collection<int, Request> */
    public function recorded() {}
}

/** @method static Collection recorded() */
class Http
{
    protected static function getFacadeAccessor()
    {
        return Factory::class;
    }
}

function test(): void
{
    takesResponse(Http::recorded()->first());
}
"#;
    let diags = collect(php);
    let mismatches = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        mismatches.iter().any(|m| m.contains("Request")),
        "The concrete `Collection<int, Request>` must type the facade call, not the tag's bare `Collection`: {mismatches:?}",
    );
}

#[test]
fn a_conditional_keyed_on_a_method_template_is_decided_by_its_argument() {
    let php = r#"<?php
class Alpha {}
class Beta {}

class Picker
{
    /**
     * @template T
     * @param T $value
     * @return (T is int ? Alpha : Beta)
     */
    public function pick($value) {}

    /**
     * @template T of string
     * @param T $value
     * @return (T is 'a' ? Alpha : Beta)
     */
    public function pickLiteral(string $value) {}
}

function takesAlpha(Alpha $a): void {}
function takesBeta(Beta $b): void {}

function test(Picker $picker): void
{
    takesAlpha($picker->pick(1));
    takesBeta($picker->pick('x'));
    takesAlpha($picker->pickLiteral('a'));
    takesBeta($picker->pickLiteral('b'));
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A conditional keyed on the method's own @template must be decided by the argument that binds it: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── class-string<T>|T union binds T to the class, not the class-string ─────

#[test]
fn variadic_class_string_or_instance_union_binds_inner_class() {
    // The Mockery pattern: `mock(...$args)` declares
    // `@param array<class-string<TMock>|TMock|...> $args`. Passing
    // `Foo::class` must bind TMock to Foo (matching the
    // `class-string<TMock>` alternative), not to `class-string<Foo>`,
    // so the returned mock satisfies a parameter typed `Foo`.
    let php = r#"<?php
interface LegacyMockInterface {}
interface MockInterface {}
interface Connector {}

class MockFactory
{
    /**
     * @template TMock of object
     *
     * @param array<class-string<TMock>|TMock|Closure(LegacyMockInterface&MockInterface&TMock):LegacyMockInterface&MockInterface&TMock|array<TMock>> $args
     *
     * @return LegacyMockInterface&MockInterface&TMock
     */
    public static function mock(...$args) {}
}

function takes(Connector $c): void {}

function test(): void
{
    $mock = MockFactory::mock(Connector::class);
    takes($mock);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "TMock must bind to Connector, not class-string<Connector>: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn variadic_class_string_or_instance_union_binds_instance_directly() {
    // Same union hint, but passing an object instance instead of a
    // `::class` constant must bind TMock directly to the instance type.
    let php = r#"<?php
interface LegacyMockInterface {}
interface MockInterface {}
interface Connector {}
class RealConnector implements Connector {}

class MockFactory
{
    /**
     * @template TMock of object
     *
     * @param array<class-string<TMock>|TMock|array<TMock>> $args
     *
     * @return LegacyMockInterface&MockInterface&TMock
     */
    public static function mock(...$args) {}
}

function takes(Connector $c): void {}

function test(): void
{
    $mock = MockFactory::mock(new RealConnector());
    takes($mock);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "TMock must bind to RealConnector when given an instance: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn unwrapped_class_string_or_instance_union_binds_inner_class() {
    // The container pattern without an array wrapper:
    // `@param class-string<T>|T $abstract` with `Foo::class` must bind
    // T to Foo, not to class-string<Foo>.
    let php = r#"<?php
interface Connector {}

class Container
{
    /**
     * @template T of object
     *
     * @param class-string<T>|T $abstract
     *
     * @return T
     */
    public static function make($abstract) {}
}

function takes(Connector $c): void {}

function test(): void
{
    $instance = Container::make(Connector::class);
    takes($instance);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "T must bind to Connector, not class-string<Connector>: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Template bindings must not leak across call sites ───────────────────────

#[test]
fn template_binding_does_not_leak_across_call_sites() {
    // Two methods each pass a differently-typed local variable (both named
    // `$stmt`) through a pair of `@template T` identity helpers.  The chain
    // resolution cache keys call chains by subject text, so without a scope
    // discriminator the binding `T => ForNode` from the first method would
    // leak into the second, wrongly flagging the second call's argument.
    let php = r#"<?php
class Node {}
class Stmt extends Node {}
class ForNode extends Stmt {}
class WhileNode extends Stmt {}

class Parser
{
    /**
     * @template T of Node
     * @param T $node
     * @return T
     */
    protected function setPositions(Node $node): Node
    {
        return $node;
    }

    /**
     * @template T of Stmt
     * @param T $stmt
     * @return T
     */
    private function parseBody(Stmt $stmt): Stmt
    {
        return $stmt;
    }

    private function parseFor(): ForNode
    {
        $stmt = new ForNode();
        return $this->setPositions($this->parseBody($stmt));
    }

    private function parseWhile(): WhileNode
    {
        $stmt = new WhileNode();
        return $this->setPositions($this->parseBody($stmt));
    }
}
"#;
    let diags = collect_slow(php);
    assert!(
        !has_type_error(&diags),
        "Template bindings leaked across call sites: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn per_site_binding_still_flags_real_mismatch() {
    // Same identity-helper call text at two sites with differently-typed
    // `$node`.  The first site is well-typed; the second passes the wrong
    // type onward.  The per-site cache discriminator must keep the second
    // site's binding distinct so the real mismatch is still reported (and
    // not masked by sharing the first site's clean result).
    let php = r#"<?php
class Alpha {}
class Beta {}

function needsAlpha(Alpha $a): void {}

class Helper
{
    /**
     * @template T
     * @param T $node
     * @return T
     */
    public function identity($node)
    {
        return $node;
    }

    public function ok(): void
    {
        $node = new Alpha();
        needsAlpha($this->identity($node));
    }

    public function bad(): void
    {
        $node = new Beta();
        needsAlpha($this->identity($node));
    }
}
"#;
    let diags = collect_slow(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "Expected exactly one mismatch (the Beta site), got: {msgs:?}"
    );
    assert!(
        msgs[0].contains("Alpha") && msgs[0].contains("Beta"),
        "Expected Alpha/Beta mismatch, got: {msgs:?}"
    );
}

#[test]
fn no_diagnostic_for_imported_type_alias_param_with_two_leading_spaces() {
    // A method typed `@param CountParams $query`, where `CountParams` is
    // declared via `@phpstan-type` on another class and pulled in with
    // `@phpstan-import-type`, must not be treated as a class reference.
    // The import tag is written with two spaces after the asterisk — the
    // style found in real vendor code — which previously caused the tag
    // to be dropped, leaving the alias to be namespace-resolved as a
    // class and flagged against the passed array shape.
    use crate::common::create_psr4_workspace;

    let files = vec![
        (
            "src/Types.php",
            r#"<?php
namespace App;

/**
 * @phpstan-type CountParams array{
 *     index: string,
 *     body?: array<mixed>,
 * }
 */
class ElasticsearchTypes {}
"#,
        ),
        (
            "src/Service.php",
            r#"<?php
namespace App;

/**
 *  @phpstan-import-type CountParams from ElasticsearchTypes
 */
class Service {
    /**
     * @param CountParams $query
     */
    public function count(array $query = []): int { return 0; }
}
"#,
        ),
        (
            "src/Caller.php",
            r#"<?php
namespace App;

class Caller {
    public function run(Service $service): void {
        $service->count([
            'index' => 'foo',
            'body' => ['x' => 1],
        ]);
    }
}
"#,
        ),
    ];

    let composer = r#"{"autoload":{"psr-4":{"App\\":"src/"}}}"#;
    let (backend, dir) = create_psr4_workspace(composer, &files);
    for (rel_path, php) in &files {
        let file_uri = crate::common::file_uri(&dir.path().join(rel_path));
        backend.update_ast(&file_uri, php);
    }
    let uri = crate::common::file_uri(&dir.path().join("src/Caller.php"));
    let content = files[2].1;
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(&uri, content, &mut diags);
    assert!(
        !has_type_error(&diags),
        "Imported type alias parameter must not be treated as a class, got: {}",
        messages_with_code(&diags, "type_mismatch_argument").join(", ")
    );
}

/// A `new ReflectionClass($classString)` where the argument is a
/// `class-string<T>` binds the class template parameter `T` to the object
/// type, not the class-string itself.  The phpstorm-stubs constructor is
/// annotated `@param class-string<T>|T $objectOrClass` but its native hint
/// comes from a `#[LanguageLevelTypeAware]` attribute resolving to
/// `object|string`.  The docblock type must still refine that native union
/// so `$reflection->newInstanceArgs(...)` resolves to `T` (the
/// instance), not `class-string<T>`.
#[test]
fn no_false_positive_for_reflection_class_new_instance_args() {
    const REFLECTION_STUB: &str = r#"<?php
/**
 * @template T of object
 */
class ReflectionClass {
    /** @param class-string<T>|T $objectOrClass */
    public function __construct(#[LanguageLevelTypeAware(['8.0' => 'object|string'], default: '')] $objectOrClass) {}
    /** @return T */
    public function newInstanceArgs(array $args = []): object {}
}
"#;
    let mut class_stubs: std::collections::HashMap<&'static str, &'static str> =
        std::collections::HashMap::new();
    class_stubs.insert("ReflectionClass", REFLECTION_STUB);
    let backend = phpantom_lsp::Backend::new_test_with_all_stubs(
        class_stubs,
        std::collections::HashMap::new(),
        std::collections::HashMap::new(),
    );
    let uri = "file:///reflection.php";
    let content = r#"<?php
class AbstractASTNode {}
class ASTAnonymousClass {}

class Test {
    protected function createNodeInstance(): AbstractASTNode|ASTAnonymousClass
    {
        /** @var class-string<AbstractASTNode|ASTAnonymousClass> */
        $class = substr(static::class, 0, -4);

        $reflection = new ReflectionClass($class);

        return $reflection->newInstanceArgs([__METHOD__]);
    }
}
"#;

    backend.update_ast(uri, content);
    let mut out = Vec::new();
    backend.collect_return_type_diagnostics(uri, content, &mut out);
    assert!(
        out.is_empty(),
        "newInstanceArgs on ReflectionClass<T> should resolve to the instance type, \
         not a class-string, got: {out:?}"
    );
}

/// The same call against the *embedded* stubs, which declare
/// `newInstanceArgs()` as `@return T|null`.  The method throws rather
/// than returning null, so the instance it builds is as non-null as the
/// one `newInstance()` returns and neither call needs a null check.
#[test]
fn reflection_class_new_instance_args_is_not_nullable() {
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///reflection_new_instance_args.php";
    let content = r#"<?php
class Node {}

class NodeBuilder {
    public function fromArgs(): Node
    {
        /** @var class-string<Node> $class */
        $class = substr(static::class, 0, -7);
        $reflection = new ReflectionClass($class);

        return $reflection->newInstanceArgs([__METHOD__]);
    }

    public function fromVariadic(): Node
    {
        /** @var class-string<Node> $class */
        $class = substr(static::class, 0, -7);
        $reflection = new ReflectionClass($class);

        return $reflection->newInstance(__METHOD__);
    }
}
"#;
    backend.update_ast(uri, content);
    let mut out = Vec::new();
    backend.collect_return_type_diagnostics(uri, content, &mut out);
    assert!(
        out.is_empty(),
        "newInstanceArgs must match newInstance and return a plain Node, got: {out:?}"
    );
}

/// PHP calls an autoloader with the name of the class it is looking for,
/// so an untyped `$class` parameter is a `string` even though the stub
/// only says `callable`.  Without that, string builtins applied to it
/// return their full union and the next call reports a mismatch.
#[test]
fn spl_autoload_register_closure_param_is_a_string() {
    let diags = collect_with_full_stubs(
        r#"<?php
spl_autoload_register(function ($class): void {
    $file = __DIR__ . strtr(str_replace('App\\', '', $class), '\\', '/') . '.php';
    require $file;
});
"#,
    );
    assert!(
        diags.is_empty(),
        "An autoloader's $class parameter should be inferred as string, got: {diags:?}"
    );
}

/// The patched callback type keeps its nullable wrapper: registering the
/// default autoloader by passing no callback at all is still valid.
#[test]
fn spl_autoload_register_still_accepts_no_callback() {
    let diags = collect_with_full_stubs(
        r#"<?php
function myAutoload(string $class): void { echo $class; }

spl_autoload_register();
spl_autoload_register(null);
spl_autoload_register('myAutoload');
"#,
    );
    assert!(
        diags.is_empty(),
        "spl_autoload_register must still accept a null or string callback, got: {diags:?}"
    );
}

// ─── model-property<Model> type validation ──────────────────────────────────

#[test]
fn no_false_positive_model_property_valid_column() {
    let php = r#"<?php
class Process {
    public string $name;
    public int $status;
}

class Service {
    /** @param model-property<Process> $column */
    public function sortBy(string $column): void {}
}

function test(): void {
    $svc = new Service();
    $svc->sortBy('name');
    $svc->sortBy('status');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A string literal naming a valid property must satisfy model-property<Model>: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn model_property_flags_invalid_column() {
    let php = r#"<?php
class Process {
    public string $name;
    public int $status;
}

class Service {
    /** @param model-property<Process> $column */
    public function sortBy(string $column): void {}
}

function test(): void {
    $svc = new Service();
    $svc->sortBy('nonexistent');
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A string literal that is NOT a property of the model should be flagged"
    );
}

#[test]
fn no_false_positive_model_property_non_literal_string() {
    let php = r#"<?php
class Process {
    public string $name;
    public int $status;
}

class Service {
    /** @param model-property<Process> $column */
    public function sortBy(string $column): void {}
}

function test(string $col): void {
    $svc = new Service();
    $svc->sortBy($col);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A non-literal string must be accepted for model-property (MAYBE): {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn no_false_positive_model_property_to_model_property() {
    let php = r#"<?php
class Process {
    public string $name;
}

class Outer {
    /** @param model-property<Process> $column */
    public function sortBy(string $column): void {}

    /** @param model-property<Process> $col */
    public function proxy(string $col): void {
        $this->sortBy($col);
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Passing model-property to model-property of the same model must not error: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn model_property_array_flags_invalid_element() {
    let php = r#"<?php
class Process {
    public string $name;
    public int $status;
}

class Service {
    /** @param array<model-property<Process>, mixed> $params */
    public function test(array $params): void {}
}

function test(): void {
    $svc = new Service();
    $svc->test(['nonexistent' => 1]);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A string literal in an array that is NOT a property of the model should be flagged"
    );
}

#[test]
fn no_false_positive_model_property_array_valid_elements() {
    let php = r#"<?php
class Process {
    public string $name;
    public int $status;
}

class Service {
    /** @param array<model-property<Process>, mixed> $params */
    public function test(array $params): void {}
}

function test(): void {
    $svc = new Service();
    $svc->test(['name' => 1, 'status' => 2]);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "Valid property names in an array should not be flagged: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn model_property_list_flags_invalid_value() {
    let php = r#"<?php
class Process {
    public string $name;
    public int $status;
}

class Service {
    /** @param list<model-property<Process>> $columns */
    public function test(array $columns): void {}
}

function test(): void {
    $svc = new Service();
    $svc->test(['nonexistent']);
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "A string literal value in a list that is NOT a property should be flagged"
    );
}

// ─── Built-in names shadowed by vendor polyfills ─────────────────────────────

/// A vendor polyfill (e.g. symfony/polyfill-php84) may declare a legacy
/// `final class RoundingMode` whose "cases" are plain int constants,
/// registered in the classmap alongside the real built-in enum.  The
/// embedded stub must win: `RoundingMode::HalfAwayFromZero` passed to a
/// `RoundingMode` parameter is an enum case, not an int.
#[test]
fn builtin_enum_case_prefers_stub_over_polyfill_classmap_entry() {
    let backend = create_test_backend_with_full_stubs();

    // Simulate the polyfill's legacy-class variant on disk, registered
    // in the classmap under the built-in's global name.
    let dir = tempfile::tempdir().expect("failed to create temp dir");
    let polyfill = dir.path().join("RoundingMode.php");
    std::fs::write(
        &polyfill,
        concat!(
            "<?php\n",
            "if (\\PHP_VERSION_ID < 80100) {\n",
            "    final class RoundingMode\n",
            "    {\n",
            "        const HalfAwayFromZero = 0;\n",
            "        const HalfTowardsZero = 1;\n",
            "        const HalfEven = 2;\n",
            "    }\n",
            "}\n",
        ),
    )
    .expect("failed to write polyfill file");
    {
        let mut idx = backend.fqn_uri_index().write();
        idx.insert(
            "RoundingMode".to_string(),
            Uri::from_file_path(&polyfill).unwrap().to_string(),
        );
    }

    let php = r#"<?php
function takes_mode(RoundingMode $mode): void {}

function test(): void {
    takes_mode(RoundingMode::HalfAwayFromZero);
}
"#;
    let uri = "file:///test.php";
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut out);
    assert!(
        !has_type_error(&out),
        "Enum case of a built-in must resolve to the enum, not the polyfill's int constant: {:?}",
        messages_with_code(&out, "type_mismatch_argument")
    );
}

// ─── Inherited @param docblock on an override ───────────────────────────────

/// PHP forces an override to restate the native hint, so the ancestor's
/// `@param` (narrowed by `@implements`) still describes what arrives.
#[test]
fn no_diagnostic_for_param_narrowed_by_inherited_template_docblock() {
    let php = r#"<?php
class Node {}
class CallLike extends Node {}
/** @template-covariant TNodeType of Node */
interface Rule {
    /** @param TNodeType $node */
    public function processNode(Node $node): array;
}
class Helper {
    public function take(CallLike $c): int { return 1; }
}
/** @implements Rule<CallLike> */
final class MyRule implements Rule {
    private Helper $h;
    public function processNode(Node $node): array {
        $this->h->take($node);
        return [];
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "@implements Rule<CallLike> narrows $$node to CallLike, got: {diags:?}"
    );
}

/// The inherited docblock only applies when the override kept the
/// ancestor's native hint.  Widening it deliberately keeps the wider type.
#[test]
fn flags_param_where_override_widened_the_native_hint() {
    let php = r#"<?php
class Node {}
class CallLike extends Node {}
/** @template-covariant TNodeType of CallLike */
interface Rule {
    /** @param TNodeType $node */
    public function processNode(CallLike $node): array;
}
class Helper {
    public function take(CallLike $c): int { return 1; }
}
/** @implements Rule<CallLike> */
final class MyRule implements Rule {
    private Helper $h;
    public function processNode(mixed $node): array {
        return [];
    }
}
class Caller {
    public function go(Helper $h, Node $n): void {
        $h->take($n);
    }
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "a plain Node argument is still flagged against a CallLike param, got: {diags:?}"
    );
}

// ─── match ($x::class) arm narrowing ────────────────────────────────────────

/// A `match ($node::class)` dispatch table narrows the subject in each arm,
/// so passing it to a handler declared for that exact class is fine.  This
/// is how visitor dispatch is written since PHP 8.
#[test]
fn no_diagnostic_for_argument_narrowed_by_match_on_class_constant() {
    let php = r#"<?php
class Node {}
class CallLike extends Node {}
class StaticCall extends Node {}
class FuncCall extends Node {}
class Visitor {
    public function visitStaticCall(StaticCall $node): void {}
    public function visitFuncCall(FuncCall $node): void {}
    public function visitCall(CallLike $node): void {}
    public function dispatch(Node $node): void {
        match ($node::class) {
            StaticCall::class => $this->visitStaticCall($node),
            FuncCall::class => $this->visitFuncCall($node),
            default => null,
        };
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "match ($$node::class) arms should narrow the argument, got: {diags:?}"
    );
}

#[test]
fn flags_argument_in_match_arm_that_narrows_to_a_different_class() {
    let php = r#"<?php
class Node {}
class StaticCall extends Node {}
class FuncCall extends Node {}
class Visitor {
    public function visitFuncCall(FuncCall $node): void {}
    public function dispatch(Node $node): void {
        match ($node::class) {
            StaticCall::class => $this->visitFuncCall($node),
            default => null,
        };
    }
}
"#;
    let diags = collect(php);
    assert!(
        has_type_error(&diags),
        "an arm narrowed to StaticCall cannot feed a FuncCall param, got: {diags:?}"
    );
}

#[test]
fn no_diagnostic_or_short_circuit_narrows_null_for_rhs_call() {
    // Issue #325: `$x === null || !take_not_null($x)` — the RHS only
    // executes when `$x` is NOT null, so `$x` is `int` there.
    let php = r#"<?php
function take_not_null(int $x): void {}

function test(): void {
    $x = isset($_POST['x']) ? (int) $_POST['x'] : null;

    if ($x === null || !take_not_null($x)) {
        return;
    }
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "OR short-circuit should narrow $x to int on RHS, got: {diags:?}"
    );
}

#[test]
fn conditional_nested_in_generic_return_collapses_against_call_args() {
    // `groupBy('key')` returns `static<($groupBy is array|string ? array-key
    // : TGroupKey), …>`. Grouping by a string decides the condition, so the
    // result's key type is `array-key` and a string key satisfies `get()`.
    // Left unevaluated, the conditional binds to `TKey` and no argument can
    // ever match it.
    let php = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
class Coll
{
    /**
     * @template TGroupKey of array-key
     *
     * @param  (callable(TValue, TKey): TGroupKey)|array|string  $groupBy
     * @return static<
     *  ($groupBy is (array|string)
     *      ? array-key
     *      : TGroupKey),
     *  static<TKey, TValue>
     * >
     */
    public function groupBy($groupBy) {}

    /**
     * @param  TKey  $key
     * @return TValue|null
     */
    public function get($key) {}
}

function test(Coll $c): void
{
    $c->groupBy('key')->get('bucket');
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "a conditional nested in the generic return must collapse against the call args, got: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn undecided_conditional_param_type_compares_as_branch_union() {
    // The condition names a parameter of an earlier call, so it cannot be
    // decided here. The value still satisfies one branch or the other, so
    // compare against `int|string` — a string passes, an object does not.
    let php = r#"<?php
class Bucket {}

class Holder
{
    /** @param ($unknown is int ? int : string) $key */
    public function take($key): void {}
}

function test(Holder $h): void
{
    $h->take('bucket');
    $h->take(new Bucket());
}
"#;
    let diags = collect(php);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "only the DateTime argument may be rejected, got: {messages:?}"
    );
    assert!(
        messages[0].contains("expects int|string"),
        "the message must name the collapsed branch union, got: {messages:?}"
    );
}

/// A generic class instantiated with no template-binding constructor
/// argument resolves its template params to their declared bounds, and the
/// resulting `Foo<bound>` type must carry the class's fully qualified name.
/// A short base name is unloadable from the call site's namespace, so the
/// value looked incompatible with a parameter typed by the same class.
#[test]
fn instantiated_generic_resolved_to_bounds_matches_plain_parameter() {
    use crate::common::create_psr4_workspace;

    const COMPOSER: &str =
        r#"{"autoload": {"psr-4": {"App\\": "app/", "Acme\\Decimal\\": "dec/"}}}"#;
    let (backend, dir) = create_psr4_workspace(
        COMPOSER,
        &[
            (
                "dec/Decimal.php",
                r#"<?php
namespace Acme\Decimal;

/**
 * @template-covariant TNotZero of bool = bool
 */
final class Decimal {
    public function __construct(int|self|string $value) {}
}
"#,
            ),
            (
                "app/Helper.php",
                r#"<?php
namespace App;

use Acme\Decimal\Decimal;

class Helper {
    public static function formatPrice(Decimal $amount): string { return ''; }
}
"#,
            ),
        ],
    );
    let uri = crate::common::file_uri(&dir.path().join("app/Run.php"));
    let php = "<?php\n\\App\\Helper::formatPrice(new \\Acme\\Decimal\\Decimal('0.00'));\n";
    backend.update_ast(&uri, php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics(&uri, php, &mut out);
    assert!(
        !has_type_error(&out),
        "expected no type error, got {:?}",
        messages_with_code(&out, "type_mismatch_argument")
    );
}

/// An unexpanded `@phpstan-type` alias used with generic arguments
/// (`Results<int>`) is as unverifiable as the bare alias name, so it must
/// not produce a mismatch either.
#[test]
fn unloadable_short_generic_name_does_not_report_a_mismatch() {
    let php = r#"<?php
/**
 * @param Results<int> $r
 */
function takesResults($r): void {}

takesResults([1, 2]);
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "expected no type error, got {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

// ─── Re-keying callbacks rebind the key template ────────────────────────────

/// A generic collection shaped like Laravel's `Illuminate\Support\Collection`:
/// `keyBy()` re-keys it, so the key template of the returned collection comes
/// from the callback's return type.
const REKEYING_COLLECTION: &str = r#"<?php
class Item {
    public string $slug = '';

    public function getSlug(): string { return $this->slug; }

    /** @return array<string, Item> */
    public function toPair(): array { return ['x' => $this]; }
}

/**
 * @template TKey of array-key
 * @template TValue
 */
class Coll
{
    /**
     * @template TNewKey of array-key
     *
     * @param (callable(TValue, TKey): TNewKey)|array|string $keyBy
     * @return static<($keyBy is (array|string) ? array-key : TNewKey), TValue>
     */
    public function keyBy($keyBy) {}

    /**
     * @template TMapWithKeysKey of array-key
     * @template TMapWithKeysValue
     *
     * @param callable(TValue, TKey): array<TMapWithKeysKey, TMapWithKeysValue> $callback
     * @return static<TMapWithKeysKey, TMapWithKeysValue>
     */
    public function mapWithKeys(callable $callback) {}

    /** @param TKey|null $key */
    public function get($key) {}
}

/** @extends Coll<int, Item> */
final class ItemCollection extends Coll {}
"#;

/// Build a source file that re-keys a `Coll<int, Item>` with `$callback` and
/// then looks the result up with an argument no key type accepts, so the
/// diagnostic spells out the key type `get()` was checked against.
fn rekeyed_lookup_message(callback: &str, chained: bool) -> String {
    let call = if chained {
        format!("$c->keyBy({callback})->get([1]);")
    } else {
        format!("$keyed = $c->keyBy({callback});\n$keyed->get([1]);")
    };
    let php = format!(
        "{REKEYING_COLLECTION}\n/** @var Coll<int, Item> $c */\n$c = new Coll();\n{call}\n"
    );
    let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "expected exactly one type error for `{callback}`, got {messages:?}"
    );
    messages.into_iter().next().unwrap()
}

#[test]
fn keyby_with_annotated_callback_rebinds_the_key_template() {
    for chained in [false, true] {
        assert!(
            rekeyed_lookup_message("fn (Item $i): string => $i->slug", chained)
                .contains("expects string|null"),
            "chained={chained}"
        );
    }
}

/// `static fn` and `static function` are ordinary closure literals; the
/// modifier must not stop the callback's return type from binding the
/// template.
#[test]
fn keyby_with_static_callback_rebinds_the_key_template() {
    for callback in [
        "static fn (Item $i): string => $i->slug",
        "static function (Item $i): string { return $i->slug; }",
    ] {
        for chained in [false, true] {
            assert!(
                rekeyed_lookup_message(callback, chained).contains("expects string|null"),
                "callback={callback} chained={chained}"
            );
        }
    }
}

/// Without a return-type annotation the callback's body is the only source
/// for the key type, so it has to survive into the resolved call.
#[test]
fn keyby_with_unannotated_callback_binds_the_key_from_the_body() {
    for callback in [
        "fn (Item $i) => $i->slug",
        "function (Item $i) { return $i->slug; }",
    ] {
        for chained in [false, true] {
            assert!(
                rekeyed_lookup_message(callback, chained).contains("expects string|null"),
                "callback={callback} chained={chained}"
            );
        }
    }
}

/// A body that is a *call* has to bind the template from the callee's return
/// type, just like a body that is a property read or a literal.
#[test]
fn keyby_with_unannotated_call_body_binds_the_key_from_the_return_type() {
    for callback in [
        "fn (Item $i) => $i->getSlug()",
        "function (Item $i) { return $i->getSlug(); }",
    ] {
        for chained in [false, true] {
            assert!(
                rekeyed_lookup_message(callback, chained).contains("expects string|null"),
                "callback={callback} chained={chained}"
            );
        }
    }
}

// ─── A standalone `@var` docblock narrows a non-Expression statement ───────

/// A generic collection with a `get()` whose parameter type comes from the
/// class-level `@template`, matching Laravel's `Illuminate\Support\Collection`.
const GENERIC_COLLECTION: &str = r#"<?php
namespace App\Models;

class Loaf {}

/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection
{
    /** @param TKey|null $key */
    public function get($key) {}
}
"#;

/// A standalone `/** @var Collection<string, Loaf> $byName */` followed by
/// an `echo` (rather than a bare `$byName->get(...)` expression statement)
/// used to lose the `<string, Loaf>` generic arguments once the diagnostic
/// scope cache was active: the cache recorded the pre-docblock scope at the
/// echo statement's start offset and never re-recorded it after the
/// docblock was applied, so a lookup for the call site inside the echo's
/// expression saw `$byName` typed only as bare `Collection` and fell back
/// to `TKey`'s bound (`array-key`) instead of the annotated `string`. Every
/// Blade `{{ $byName->get(...) }}` compiles to exactly this shape
/// (`echo e( $byName->get(...) );`), which is how the bug originally
/// surfaced.
#[test]
fn standalone_var_docblock_narrows_echo_statement() {
    let php = format!(
        "{GENERIC_COLLECTION}\nfunction e($x) {{ return $x; }}\n\
         function render() {{\n\
         /** @var \\App\\Models\\Collection<string, \\App\\Models\\Loaf> $byName */\n\
         echo e( $byName->get([1]) );\n}}\n"
    );
    let diags = collect_slow(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().any(|m| m.contains("expects string|null")),
        "expected TKey to narrow to string, got {msgs:?}"
    );
}

// ─── A union parameter hint binds through the alternative that matches ──────

/// `Collection::wrap()`'s shape: the argument is either the element itself or
/// a container of elements, so the template binds one level deeper for a
/// container argument and directly for a scalar one.
const UNION_WRAP_COLLECTION: &str = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
class Wrapper
{
    /**
     * @template TWrapValue
     *
     * @param  iterable<array-key, TWrapValue>|TWrapValue  $value
     * @return static<array-key, TWrapValue>
     */
    public static function wrap($value) {}

    /** @param TValue $value */
    public function push($value) {}
}

/** @return array<string> */
function names(): array { return []; }
"#;

/// Report the type error `push()` raises for `Wrapper::wrap($arg)`, which
/// spells out what `TWrapValue` bound to.
fn wrapped_push_message(arg: &str) -> String {
    let php = format!("{UNION_WRAP_COLLECTION}\n$w = Wrapper::wrap({arg});\n$w->push([1]);\n");
    let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "expected exactly one type error for `{arg}`, got {messages:?}"
    );
    messages.into_iter().next().unwrap()
}

#[test]
fn a_container_argument_binds_the_template_through_the_iterable_alternative() {
    assert!(wrapped_push_message("names()").contains("expects string"));
}

/// The bare `TWrapValue` alternative matches anything, so it must still win
/// when the argument is not a container.
#[test]
fn a_scalar_argument_binds_the_template_through_the_bare_alternative() {
    assert!(wrapped_push_message("'solo'").contains("expects string"));
}

/// An array *literal* argument resolves to a bare `array` with no element
/// type, unlike a variable or call typed `array<string>`. The iterable
/// alternative must still bind through its element rather than leaving
/// `TWrapValue` unbound.
#[test]
fn an_array_literal_argument_binds_the_template_through_the_iterable_alternative() {
    assert!(wrapped_push_message("['a', 'b']").contains("expects string"));
}

// ─── A method-level template survives into a directly chained call ──────────

/// A generic wrapper with both a static factory and an instance method that
/// bind a method-level `@template` from their argument and return a re-typed
/// wrapper.  `push()` then reports what that template bound to.
const METHOD_TEMPLATE_FACTORY: &str = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
class Wrapper
{
    /**
     * @template TMakeValue
     *
     * @param  iterable<array-key, TMakeValue>  $value
     * @return static<array-key, TMakeValue>
     */
    public static function make($value) {}

    /**
     * @template TReValue
     *
     * @param  iterable<array-key, TReValue>  $value
     * @return static<array-key, TReValue>
     */
    public function rewrap($value) {}

    /** @param TValue $value */
    public function push($value) {}
}

/** @return array<string> */
function names(): array { return []; }
"#;

/// Report the type error `push()` raises for `$expr->push([1])`, where the
/// receiver is a call that binds a method-level template.
fn factory_push_message(expr: &str) -> String {
    let php = format!("{METHOD_TEMPLATE_FACTORY}\n{expr}->push([1]);\n");
    let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "expected exactly one type error for `{expr}`, got {messages:?}"
    );
    messages.into_iter().next().unwrap()
}

#[test]
fn a_static_factory_binds_its_template_into_a_chained_call() {
    assert!(factory_push_message("Wrapper::make(names())").contains("expects string"));
}

#[test]
fn an_instance_method_binds_its_template_into_a_chained_call() {
    let php = format!("{METHOD_TEMPLATE_FACTORY}\n$w = new Wrapper();\n");
    assert!(
        messages_with_code(
            &collect(&format!("{php}$w->rewrap(names())->push([1]);\n")),
            "type_mismatch_argument"
        )
        .concat()
        .contains("expects string")
    );
}

#[test]
fn a_static_factory_binds_its_template_through_a_variable() {
    let php = format!("{METHOD_TEMPLATE_FACTORY}\n$w = Wrapper::make(names());\n$w->push([1]);\n");
    assert!(
        messages_with_code(&collect(&php), "type_mismatch_argument")
            .concat()
            .contains("expects string")
    );
}

/// A collection subclass that fixes its key/value templates purely
/// through `@extends` (no `@template` of its own, `ItemCollection` from
/// `REKEYING_COLLECTION`) is still the subclass after `keyBy()`, but keyed
/// by what the callback returns: `get()` is checked against the new key,
/// not the `int` that `@extends` fixes.
#[test]
fn keyby_on_an_extends_fixed_subclass_rekeys_its_binding() {
    for (callback, key) in [
        ("fn (Item $i): string => $i->slug", "string"),
        ("'slug'", "array-key"),
    ] {
        for chained in [false, true] {
            let call = if chained {
                format!("$c->keyBy({callback})->get([1]);")
            } else {
                format!("$keyed = $c->keyBy({callback});\n$keyed->get([1]);")
            };
            let php = format!("{REKEYING_COLLECTION}\n$c = new ItemCollection();\n{call}\n");
            let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
            assert_eq!(
                messages.len(),
                1,
                "{callback}, chained={chained}, got {messages:?}"
            );
            assert!(
                messages[0].contains(&format!("expects {key}|null")),
                "{callback}, chained={chained}: {messages:?}"
            );
        }
    }
}

/// The subclass stays itself after re-keying, and the receiver it was
/// re-keyed from keeps its own binding.
#[test]
fn keyby_on_an_extends_fixed_subclass_keeps_the_subclass() {
    let php = format!(
        "{REKEYING_COLLECTION}\n$c = new ItemCollection();\n$keyed = $c->keyBy(fn (Item $i): string => $i->slug);\n$keyed->missing();\n$keyed->get([1]);\n$c->get([1]);\n"
    );
    let mismatches = messages_with_code(&collect(&php), "type_mismatch_argument");
    assert_eq!(mismatches.len(), 2, "got {mismatches:?}");
    assert!(
        mismatches[0].contains("expects string|null"),
        "{mismatches:?}"
    );
    assert!(mismatches[1].contains("expects int|null"), "{mismatches:?}");
    let unknown = messages_with_code(
        &collect_diagnostics_with(
            &create_test_backend(),
            &php,
            Backend::collect_unknown_member_diagnostics,
        ),
        "unknown_member",
    );
    assert!(
        unknown
            .iter()
            .any(|m| m.contains("missing") && m.contains("ItemCollection")),
        "got {unknown:?}"
    );
}

// ─── mapWithKeys() binds the callback's array key/value, not its whole return type ───

/// `mapWithKeys()`'s callback returns `array<TMapWithKeysKey,
/// TMapWithKeysValue>`; the new collection's key template must come from
/// the array's *key*, not the callback's whole return type. The
/// callback's bare `: array` annotation carries no key/value info, so
/// the binding falls through to the body expression — here a call whose
/// own declared return type does.
#[test]
fn mapwithkeys_binds_the_key_from_the_callback_body_when_the_annotation_is_bare() {
    let php = format!(
        "{REKEYING_COLLECTION}\n$c = new Coll();\n$keyed = $c->mapWithKeys(fn (Item $i): array => $i->toPair());\n$keyed->get([1]);\n"
    );
    let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("expects string|null"), "{messages:?}");
}

/// Regression guard for the exact false positive reported in the
/// backlog: before the fix, `TMapWithKeysKey` bound to the callback's
/// whole return type (`array`), so a string key argument was rejected.
#[test]
fn mapwithkeys_does_not_bind_the_key_to_the_whole_return_type() {
    let php = format!(
        "{REKEYING_COLLECTION}\n$c = new Coll();\n$keyed = $c->mapWithKeys(fn (Item $i): array => ['x' => $i]);\n$keyed->get('dk');\n"
    );
    let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
    assert!(
        messages.is_empty(),
        "expected no type error, got {messages:?}"
    );
}

// ─── A null check written through `?? null` ────────────────────────────────

/// `($row['k'] ?? null) !== null` holds exactly when the entry is set and
/// not `null`, so it narrows the entry the way `isset()` does — in either
/// operand order, on a property, after a guard clause and in the `else` of
/// the `=== null` form. Read through the full pipeline, which is the one
/// that narrows a property path.
#[test]
fn a_null_check_through_a_null_coalesce_narrows_the_coalesced_value() {
    let php = r#"<?php
declare(strict_types=1);

final class Coalesce
{
    private static function take(string $value): void {}

    /** @param array{tooltip?: ?string} $cell */
    public function offset(array $cell): void
    {
        if (null !== ($cell['tooltip'] ?? null)) {
            self::take($cell['tooltip']);
        }
    }

    /** @param array{tooltip?: ?string} $cell */
    public function yoda(array $cell): void
    {
        if (($cell['tooltip'] ?? null) !== null) {
            self::take($cell['tooltip']);
        }
    }

    public function property(?Box $box): void
    {
        if (null !== ($box->label ?? null)) {
            self::take($box->label);
        }
    }

    /** @param array{tooltip?: ?string} $cell */
    public function guard(array $cell): void
    {
        if (($cell['tooltip'] ?? null) === null) {
            return;
        }
        self::take($cell['tooltip']);
    }

    public function propertyGuard(Box $box): void
    {
        if (($box->label ?? null) === null) {
            return;
        }
        self::take($box->label);
    }

    /** @param array{meta?: array{tooltip?: ?string}} $cell */
    public function nested(array $cell): void
    {
        if (($cell['meta']['tooltip'] ?? null) !== null) {
            self::take($cell['meta']['tooltip']);
        }
    }

    /** @param array{tooltip?: ?string} $cell */
    public function otherwise(array $cell): void
    {
        if (($cell['tooltip'] ?? null) === null) {
            echo 'none';
        } else {
            self::take($cell['tooltip']);
        }
    }
}

final class Box
{
    public ?string $label = null;
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only a `null` fallback ties a null check to the value: with any other
/// fallback the coalesce holds that fallback whenever the entry is unset,
/// so `($x ?? 'none') !== null` is always true.
#[test]
fn a_null_check_on_a_coalesce_onto_anything_but_null_proves_nothing() {
    let php = r#"<?php
declare(strict_types=1);

final class More
{
    private static function take(string $value): void {}

    /** @param array{tooltip?: ?string} $cell */
    public function otherFallback(array $cell): void
    {
        if (null !== ($cell['tooltip'] ?? 'none')) {
            self::take($cell['tooltip']);
        }
    }
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// `($x ?? false) !== false` is `false` when the entry is unset, `null` or
/// `false`, so passing it proves the entry set and neither of the two, in
/// the truthy branch and past a guard written as `=== false`.
#[test]
fn a_false_check_through_a_false_coalesce_narrows_the_coalesced_value() {
    let php = r#"<?php
declare(strict_types=1);

final class FalseCoalesce
{
    private static function take(string $value): void {}

    /** @param array{flag?: string|false|null} $cell */
    public function offset(array $cell): void
    {
        if (false !== ($cell['flag'] ?? false)) {
            self::take($cell['flag']);
        }
    }

    /** @param array{flag?: string|false|null} $cell */
    public function guard(array $cell): void
    {
        if (($cell['flag'] ?? false) === false) {
            return;
        }
        self::take($cell['flag']);
    }

    public function variable(string|false|null $flag): void
    {
        if (($flag ?? false) !== false) {
            self::take($flag);
        }
    }

    /** @param array{flag?: string|false|null} $cell */
    public function otherFallback(array $cell): void
    {
        if (false !== ($cell['flag'] ?? null)) {
            self::take($cell['flag']);
        }
    }
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("null"), "got {messages:?}");
}

// ─── PHPDoc pseudo-type spellings we have no model for ──────────────────────

/// A hyphenated spelling that no keyword covers used to be qualified against
/// the file's namespace and enforced as if it were a class, so every call site
/// was checked against a type nothing can satisfy.
#[test]
fn unmodelled_pseudo_type_param_does_not_reject_every_argument() {
    let php = r#"<?php
namespace App;

/** @param arraylike-object $value */
function acceptsArraylikeObject($value): void {}

acceptsArraylikeObject('123');
acceptsArraylikeObject(42);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(
        messages.is_empty(),
        "expected no type error for an unmodelled spelling, got {messages:?}"
    );
}

#[test]
fn decimal_int_string_param_accepts_numeric_strings_only() {
    let php = r#"<?php
namespace App;

/** @param decimal-int-string $value */
function acceptsDecimalIntString($value): void {}

acceptsDecimalIntString('123');
acceptsDecimalIntString(42);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("got 42"), "got {messages:?}");
}

/// `pure-callable` is recognized; only its purity is unmodelled. Widening it to
/// `callable` keeps the check that a non-callable argument is wrong.
#[test]
fn pure_callable_param_still_rejects_a_non_callable() {
    let php = r#"<?php
namespace App;

/** @param pure-callable $value */
function acceptsPureCallable($value): void {}

acceptsPureCallable(static fn (int $v): int => $v + 1);
acceptsPureCallable(1);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("callable"), "{messages:?}");
}

/// `value-of<T>` over a concrete shape is the union of the shape's values, so
/// a value of the shape passes and one of its *keys* does not.
#[test]
fn value_of_over_a_concrete_shape_is_enforced_as_its_value_union() {
    let php = r#"<?php
namespace App;

/** @param value-of<array{a: int, b: int}> $value */
function acceptsShapeValue($value): void {}

acceptsShapeValue(1);
acceptsShapeValue('a');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'a'"), "{messages:?}");
}

/// `key-of<T>` likewise, in the other direction.
#[test]
fn key_of_over_a_concrete_shape_is_enforced_as_its_key_union() {
    let php = r#"<?php
namespace App;

/** @param key-of<array{name: string, age: int}> $key */
function acceptsShapeKey($key): void {}

acceptsShapeKey('name');
acceptsShapeKey('age');
acceptsShapeKey('missing');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'missing'"), "{messages:?}");
}

/// When the operand cannot be read (here a constant on a class outside the
/// project), the operator names no set of values. It has to widen rather than
/// reject: as a parameter to the bound its result falls within, as an argument
/// to "unknown".
#[test]
fn unevaluated_key_of_widens_instead_of_rejecting() {
    let php = r#"<?php
namespace App;

/** @param key-of<\Vendor\Config::MAP> $key */
function acceptsConfigKey($key): void {}

/** @return value-of<\Vendor\Config::MAP> */
function firstValue() { return 1; }

acceptsConfigKey('debug');
acceptsConfigKey('anything');

function acceptsInt(int $value): void {}
acceptsInt(firstValue());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(
        messages.is_empty(),
        "expected no type error while the operand is unreadable, got {messages:?}"
    );
}

/// A class constant named as a type is the value it holds, so a method
/// declared `@return self::STATUS_*` over a native `int` returns `1|2`,
/// which fits a parameter typed `1|2` and not one typed `9`.
#[test]
fn class_constant_wildcard_return_is_its_constants_values() {
    let php = r#"<?php
namespace App;

class Task {
    public const STATUS_OPEN = 1;
    public const STATUS_DONE = 2;
    public const OTHER = 9;

    /** @return self::STATUS_* */
    public function status(): int { return self::STATUS_OPEN; }
}

/** @param 1|2 $status */
function acceptsStatus(int $status): void {}

/** @param 9 $other */
function acceptsOther(int $other): void {}

acceptsStatus((new Task())->status());
acceptsOther((new Task())->status());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("got 1|2"), "{messages:?}");
}

/// A parameter declared as class constants accepts their values and
/// nothing else, whichever spelling names them.
#[test]
fn class_constant_param_is_enforced_as_its_values() {
    let php = r#"<?php
namespace App;

class Status {
    public const ACTIVE = 'active';
    public const INACTIVE = 'inactive';
}

/** @param Status::* $status */
function setStatus(string $status): void {}

/** @param Status::ACTIVE $status */
function activate(string $status): void {}

setStatus('active');
setStatus('inactive');
setStatus('deleted');
activate(Status::ACTIVE);
activate('inactive');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(messages[0].contains("'deleted'"), "{messages:?}");
    assert!(messages[1].contains("'inactive'"), "{messages:?}");
}

/// The class half of `Foo::BAR` is read where the docblock was written:
/// through that file's imports and namespace, never the caller's, and a
/// global class that shares the short name is not the one meant.
#[test]
fn class_constant_type_names_its_class_where_it_was_written() {
    let php = r#"<?php
namespace {
    class Mode {
        public const FAST = 'global';
    }
}

namespace Lib\Config {
    class Mode {
        public const FAST = 'fast';
        public const SLOW = 'slow';
    }
}

namespace Lib {
    use Lib\Config\Mode as M;

    class Runner {
        /** @param M::FAST|Config\Mode::SLOW $mode */
        public static function run(string $mode): void {}
    }
}

namespace App {
    use Lib\Runner;

    Runner::run('fast');
    Runner::run('slow');
    Runner::run('global');
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'global'"), "{messages:?}");
}

/// `Foo::class` named as a type is the name of that class, read through the
/// imports of the file it was written in: `E::class` with `E` an alias is
/// the aliased class, not a class `E` nor the local `C`.
#[test]
fn class_name_reference_type_is_the_name_of_the_class_it_imports() {
    let php = r#"<?php
namespace App {
    use Other\C as E;

    class C {}

    /** @param class-string<C> $name */
    function acceptsLocal(string $name): void {}

    /**
     * @param C::class $local
     * @param E::class $imported
     */
    function check(string $local, string $imported): void {
        acceptsLocal($local);
        acceptsLocal($imported);
    }
}

namespace Other {
    class C {}
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains(r"'Other\\C'"), "{messages:?}");
}

/// A constant naming an array literal is a readable operand: `CONST[T]`
/// with `T` bound to one of its keys is that key's own value type, not the
/// union of every value the table holds.
#[test]
fn index_access_over_a_constant_resolves_per_templated_key() {
    let php = r#"<?php
namespace App;

const ID_TABLE = ['immutable' => 1, 'mutable' => 'two'];

/**
 * @template T of key-of<ID_TABLE>
 * @param T $type
 * @return ID_TABLE[T]
 */
function lookUp(string $type = 'immutable'): int|string { return ID_TABLE[$type]; }

function takesInt(int $id): void {}
function takesString(string $id): void {}

takesInt(lookUp('immutable'));
takesString(lookUp('mutable'));
takesInt(lookUp('mutable'));
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'two'"), "{messages:?}");
}

/// An omitted argument binds its template from the parameter's default
/// value, so `lookUp()` reads `CONST[T]` for the default key exactly as
/// `lookUp('immutable')` does.
#[test]
fn index_access_over_a_constant_resolves_from_a_parameter_default() {
    let php = r#"<?php
namespace App;

const ID_TABLE = ['immutable' => 1, 'mutable' => 'two'];

/**
 * @template T of key-of<ID_TABLE>
 * @param T $type
 * @return ID_TABLE[T]
 */
function lookUp(string $type = 'immutable'): int|string { return ID_TABLE[$type]; }

/**
 * @template T of key-of<ID_TABLE>
 * @param T $type
 * @return ID_TABLE[T]
 */
function lookUpString(string $type = 'mutable'): int|string { return ID_TABLE[$type]; }

function takesInt(int $id): void {}
function takesString(string $id): void {}

takesInt(lookUp());
takesString(lookUpString());
takesInt(lookUpString());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'two'"), "{messages:?}");
}

/// The same, for a method whose omitted argument defaults to a table key.
#[test]
fn index_access_over_a_constant_resolves_from_a_method_parameter_default() {
    let php = r#"<?php
namespace App;

class Ids {
    const TABLE = ['immutable' => 1, 'mutable' => 'two'];

    /**
     * @template T of key-of<Ids::TABLE>
     * @param T $type
     * @return Ids::TABLE[T]
     */
    public function lookUp(string $type = 'immutable') { return self::TABLE[$type]; }

    /**
     * @template T of key-of<Ids::TABLE>
     * @param T $type
     * @return Ids::TABLE[T]
     */
    public function lookUpString(string $type = 'mutable') { return self::TABLE[$type]; }
}

function takesInt(int $id): void {}
function takesString(string $id): void {}

$ids = new Ids();
takesInt($ids->lookUp());
takesString($ids->lookUpString());
takesInt($ids->lookUpString());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'two'"), "{messages:?}");
}

/// The same, for a class constant operand.
#[test]
fn index_access_over_a_class_constant_resolves_per_templated_key() {
    let php = r#"<?php
namespace App;

class Ids { const TABLE = ['immutable' => 1, 'mutable' => 'two']; }

/**
 * @template T of key-of<Ids::TABLE>
 * @param T $type
 * @return Ids::TABLE[T]
 */
function lookUp(string $type) { return Ids::TABLE[$type]; }

function takesInt(int $id): void {}

takesInt(lookUp('immutable'));
takesInt(lookUp('mutable'));
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// A `@template T of array<array-key, mixed>` bound from an array-literal
/// argument takes the argument's own shape, not the erased bound, so
/// `key-of<T>` projects the literal's actual keys.
#[test]
fn key_of_template_binds_to_call_site_array_literal_shape() {
    let php = r#"<?php
namespace App;

/**
 * @template T of array<array-key, mixed>
 * @param T $items
 * @return key-of<T>
 */
function firstKey(array $items) { return array_key_first($items); }

/** @param 'debug'|'verbose' $flag */
function acceptsFlagName(string $flag): void {}

acceptsFlagName(firstKey(['debug' => false, 'verbose' => true]));
acceptsFlagName(firstKey(['other' => false]));
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'other'"), "{messages:?}");
}

/// The counterpart to the `key-of` case above: `value-of<T>` over a
/// template bound from an array literal projects each element's own
/// literal value, not the scalar type it widens to.
#[test]
fn value_of_template_binds_to_call_site_array_literal_values() {
    let php = r#"<?php
namespace App;

/**
 * @template T of array<array-key, mixed>
 * @param T $items
 * @return value-of<T>
 */
function firstValue(array $items) { foreach ($items as $v) { return $v; } throw new \RuntimeException(); }

/** @param 1|10 $level */
function acceptsLevel(int $level): void {}

/** @param 'on'|'off' $mode */
function acceptsMode(string $mode): void {}

acceptsLevel(firstValue(['low' => 1, 'high' => 10]));
acceptsMode(firstValue(['a' => 'on', 'b' => 'off']));
acceptsLevel(firstValue(['high' => 99]));
acceptsMode(firstValue(['a' => 'maybe']));
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(messages[0].contains("99"), "{messages:?}");
    assert!(messages[1].contains("'maybe'"), "{messages:?}");
}

/// A `key-of<CONSTANT>` parameter constrains the call even though the
/// function declares no `@template`: the constant is as readable from a
/// plain signature as it is from a templated one.
#[test]
fn key_of_over_a_constant_is_enforced_without_a_template() {
    let php = r#"<?php
namespace App;

const ID_TABLE = ['immutable' => 1, 'mutable' => 'two'];

/** @param key-of<ID_TABLE> $key */
function acceptsKey(string $key): void {}

acceptsKey('immutable');
acceptsKey('mutable');
acceptsKey('nope');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'nope'"), "{messages:?}");
}

/// The same for a class constant read through a method parameter.
#[test]
fn key_of_over_a_class_constant_is_enforced_on_a_method() {
    let php = r#"<?php
namespace App;

class Ids {
    const TABLE = ['immutable' => 1, 'mutable' => 'two'];

    /** @param key-of<Ids::TABLE> $key */
    public function pick(string $key): void {}
}

function run(Ids $ids): void {
    $ids->pick('mutable');
    $ids->pick('nope');
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'nope'"), "{messages:?}");
}

/// And a `value-of<CONSTANT>` return is the table's value union, so a
/// caller that only accepts one half of it is reported.
#[test]
fn value_of_over_a_constant_types_an_untemplated_return() {
    let php = r#"<?php
namespace App;

const ID_TABLE = ['immutable' => 1, 'mutable' => 'two'];

/** @return value-of<ID_TABLE> */
function anyValue() { return 1; }

function takesInt(int $id): void {}
function takesIntOrString(int|string $id): void {}

takesIntOrString(anyValue());
takesInt(anyValue());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'two'"), "{messages:?}");
}

/// Inside the body, the parameter holds one of the table's keys: the
/// declaration is read where the walker seeds the scope, not only where
/// the call site checks the argument.
#[test]
fn key_of_over_a_constant_types_the_parameter_in_the_body() {
    let php = r#"<?php
namespace App;

const ID_TABLE = ['immutable' => 1, 'mutable' => 'two'];

function takesInt(int $x): void {}
function takesKey(string $x): void {}

/** @param key-of<ID_TABLE> $key */
function acceptsKey(string $key): void {
    takesKey($key);
    takesInt($key);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("'immutable'|'mutable'"),
        "{messages:?}"
    );
}

/// The same on a method, where the parameter type the walker reads comes
/// from the merged class rather than the source docblock.  Both spellings
/// of the owning class resolve.
#[test]
fn key_of_over_a_class_constant_types_a_method_parameter() {
    let php = r#"<?php
namespace App;

function takesInt(int $x): void {}

class Ids {
    const TABLE = ['immutable' => 1, 'mutable' => 'two'];

    /** @param key-of<Ids::TABLE> $key */
    public function pick(string $key): void {
        takesInt($key);
    }

    /** @param key-of<self::TABLE> $key */
    public function pickSelf(string $key): void {
        takesInt($key);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages.iter().all(|m| m.contains("'immutable'|'mutable'")),
        "{messages:?}"
    );
}

/// A callee's `value-of<Suit>` names the enum its own file sees, not the one
/// a caller in another namespace would reach by the same short name.
#[test]
fn value_of_enum_operand_is_read_in_the_declaring_namespace() {
    let php = r#"<?php
namespace {
    enum Suit: string { case Hearts = 'h'; }
    /** @param value-of<Suit> $s */
    function take(string $s): void {}
}
namespace App {
    enum Suit: string { case Other = 'x'; }
    class Runner {
        public function run(): void {
            take('h');
            take('x');
        }
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("got 'x'"), "{messages:?}");
}

/// A callee's `key-of<Ids::TABLE>` reads its class through the callee's own
/// imports, whether the caller has a same-named class or none at all.
#[test]
fn key_of_class_constant_operand_is_read_through_the_declaring_imports() {
    let php = r#"<?php
namespace Lib\Tables {
    class Ids { const TABLE = ['immutable' => 1, 'mutable' => 'two']; }
}
namespace Lib {
    use Lib\Tables\Ids;
    /** @param key-of<Ids::TABLE> $key */
    function pick(string $key): void {}
}
namespace App {
    class Ids { const TABLE = ['other' => 1]; }
    function run(): void {
        \Lib\pick('mutable');
        \Lib\pick('other');
    }
    class Runner {
        public function run(): void {
            \Lib\pick('immutable');
            \Lib\pick('nope');
        }
    }
}
namespace {
    \Lib\pick('immutable');
    \Lib\pick('nope');
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    assert!(messages[0].contains("got 'other'"), "{messages:?}");
    assert!(
        messages[1..].iter().all(|m| m.contains("got 'nope'")),
        "{messages:?}"
    );
}

// ── interface-string ────────────────────────────────────────────────

#[test]
fn a_class_name_is_not_an_interface_string() {
    // `interface-string` constrains the name the string holds, not the
    // type that name denotes, so a class that implements the interface
    // is still the wrong kind of name.
    let php = r#"<?php
namespace App;

interface SomeInterface {}

final class SomeClass implements SomeInterface {}

enum SomeEnum {}

/** @param interface-string $value */
function acceptsInterfaceString($value): void {}

acceptsInterfaceString(SomeInterface::class);
acceptsInterfaceString(SomeClass::class);
acceptsInterfaceString(SomeEnum::class);
acceptsInterfaceString('App\SomeClass');
acceptsInterfaceString('App\SomeInterface');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    assert!(
        messages.iter().all(|m| m.contains("interface-string")),
        "each message should name the expected type, got {messages:?}"
    );
}

#[test]
fn an_unknown_class_name_is_accepted_as_an_interface_string() {
    // The name may well belong to an interface in a file we never
    // indexed, and a bare `class-string` says nothing either way.
    let php = r#"<?php
namespace App;

/** @param interface-string $value */
function acceptsInterfaceString($value): void {}

/** @param class-string $name */
function forward(string $name): void {
    acceptsInterfaceString($name);
    acceptsInterfaceString('App\Unindexed');
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

#[test]
fn an_interface_string_satisfies_a_string_parameter() {
    let php = r#"<?php
namespace App;

/** @return interface-string */
function returnsInterfaceString(): string { return \Countable::class; }

function acceptsString(string $value): void {}

/** @param class-string $name */
function acceptsClassString(string $name): void {}

acceptsString(returnsInterfaceString());
acceptsClassString(returnsInterfaceString());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ── enum-string / trait-string ──────────────────────────────────────

#[test]
fn only_an_enum_name_is_an_enum_string() {
    let php = r#"<?php
namespace App;

interface SomeInterface {}
enum SomeEnum { case A; }
final class SomeClass {}
trait SomeTrait {}

/** @return enum-string */
function returnsEnumString(): string { return SomeEnum::class; }

/** @return enum-string<SomeEnum> */
function returnsBoundEnumString(): string { return SomeEnum::class; }

/** @param enum-string $value */
function acceptsEnumString($value): void {}

enum OtherEnum { case B; }

/** @param enum-string<SomeEnum> $value */
function acceptsBoundEnumString(string $value): void {}

/** @param class-string $name */
function acceptsClassString(string $name): void {}

acceptsEnumString(SomeEnum::class);
acceptsEnumString('App\SomeEnum');
acceptsEnumString('App\Unindexed');
acceptsEnumString(SomeInterface::class);
acceptsEnumString(SomeClass::class);
acceptsEnumString(SomeTrait::class);
acceptsEnumString('App\SomeClass');
acceptsClassString(returnsEnumString());
acceptsClassString(returnsBoundEnumString());
acceptsBoundEnumString(SomeEnum::class);
acceptsBoundEnumString(OtherEnum::class);
"#;
    let diags = collect_with_enum_stubs(php);
    assert!(
        messages_with_code(&diags, "type_mismatch_return").is_empty(),
        "got {diags:?}"
    );
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(messages.len(), 5, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("class-string<UnitEnum>") || m.contains("enum-string<")),
        "each message should name the expected type, got {messages:?}"
    );
}

/// PHP lets only an enum implement `UnitEnum`, so a class-string bounded by
/// it, or by an interface extending it, can only name an enum.
#[test]
fn a_class_string_of_an_enum_interface_is_an_enum_string() {
    let php = r#"<?php
namespace App;

interface HasLabel extends \BackedEnum {}
interface Plain {}

/** @param enum-string<\BackedEnum> $e */
function takesBacked(string $e): void {}
/** @param enum-string<\UnitEnum> $e */
function takesUnit(string $e): void {}
/** @param enum-string<Plain> $e */
function takesPlain(string $e): void {}

/**
 * @param class-string<\BackedEnum> $backed
 * @param class-string<HasLabel> $label
 * @param class-string<\UnitEnum> $unit
 * @param class-string<Plain> $plain
 */
function f(string $backed, string $label, string $unit, string $plain): void {
    takesBacked($backed);
    takesBacked($label);
    takesUnit($backed);
    takesUnit($unit);
    takesBacked($unit);
    takesPlain($plain);
}
"#;
    let diags = collect_with_enum_stubs(php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        [
            "Argument 1 ($e) expects enum-string<BackedEnum>, got class-string<UnitEnum>",
            "Argument 1 ($e) expects enum-string<App\\Plain>, got class-string<App\\Plain>",
        ],
    );
}

#[test]
fn only_a_trait_name_is_a_trait_string() {
    let php = r#"<?php
namespace App;

interface SomeInterface {}
trait SomeTrait {}
final class SomeClass {}
enum SomeEnum { case A; }

/** @return trait-string */
function returnsTraitString(): string { return SomeTrait::class; }

/** @param trait-string $value */
function acceptsTraitString($value): void {}

/** @param class-string $name */
function acceptsClassString(string $name): void {}

acceptsTraitString(SomeTrait::class);
acceptsTraitString('App\SomeTrait');
acceptsTraitString('App\Unindexed');
acceptsTraitString(SomeInterface::class);
acceptsTraitString(SomeClass::class);
acceptsTraitString(SomeEnum::class);
acceptsTraitString('App\SomeClass');
acceptsClassString(returnsTraitString());
"#;
    let diags = collect(php);
    assert!(
        messages_with_code(&diags, "type_mismatch_return").is_empty(),
        "got {diags:?}"
    );
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(messages.len(), 5, "got {messages:?}");
    assert!(
        messages[..4].iter().all(|m| m.contains("trait-string")),
        "got {messages:?}"
    );
}

#[test]
fn enum_and_trait_strings_satisfy_class_string_and_string_parameters() {
    let php = r#"<?php
namespace App;

/** @return enum-string */
function returnsEnumString(): string { return \UnitEnum::class; }

/** @return trait-string */
function returnsTraitString(): string { return 'App\T'; }

function acceptsString(string $value): void {}

/** @param class-string $name */
function acceptsClassString(string $name): void {}

/** @param enum-string $name */
function acceptsEnumString(string $name): void {}

/** @param trait-string $name */
function acceptsTraitString(string $name): void {}

acceptsString(returnsEnumString());
acceptsString(returnsTraitString());
acceptsClassString(returnsEnumString());
acceptsEnumString(returnsEnumString());
acceptsTraitString(returnsTraitString());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A closure whose declared return type contradicts the one the parameter's
/// `callable(...)` spelling promises is a mismatch the callee will hit on the
/// first call, not a signature we merely failed to verify.
#[test]
fn callable_spec_rejects_a_closure_returning_the_wrong_type() {
    let php = r#"<?php
declare(strict_types=1);

namespace App;

/** @param callable(int): string $callback */
function takesStringCallback(callable $callback): void {}

takesStringCallback(static fn (int $value): string => (string) $value);
takesStringCallback(static fn (int $value): int => $value);
takesStringCallback(static function (int $value): int { return $value; });
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("return type int does not satisfy string")),
        "{messages:?}"
    );
}

#[test]
fn callable_return_suffix_accepts_array_returning_closures_and_null() {
    let php = r#"<?php
namespace App;

class Question {
    /** @param (callable(string):string[])|null $callback */
    public function setAutocompleterCallback(?callable $callback): static {
        return $this;
    }
}

/** @param list<string> $users */
function configure(array $users): void {
    $question = new Question();
    $question->setAutocompleterCallback(static fn (): array => $users);
    $question->setAutocompleterCallback(static fn (string $input): array => [$input]);
    $question->setAutocompleterCallback(static function (string $input): array { return [$input]; });
    $question->setAutocompleterCallback(null);
}
"#;
    let diags = collect(php);
    assert!(diags.is_empty(), "{diags:?}");
}

#[test]
fn callable_return_suffix_still_rejects_incompatible_arguments() {
    let php = r#"<?php
declare(strict_types=1);

/** @param (callable(string):string[])|null $callback */
function configure(?callable $callback): void {}

configure(static fn (): string => 'wrong');
configure(static fn (): int => 42);
configure(42);
"#;
    let diags = collect(php);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "{diags:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("callable(string): array<string>")),
        "{messages:?}"
    );
}

/// A closure that declares no return type carries none on its resolved type,
/// and neither does a first-class callable — both have to stay silent rather
/// than be read as returning nothing.
#[test]
fn callable_spec_stays_silent_when_the_closure_declares_no_return_type() {
    let php = r#"<?php
namespace App;

/** @param callable(int): string $callback */
function takesStringCallback(callable $callback): void {}

takesStringCallback(static fn (int $value) => undefined_helper($value));
takesStringCallback(static function (int $value) { return undefined_helper($value); });
takesStringCallback(strlen(...));
takesStringCallback('strlen');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Nothing converts a callback's return value on its way back to the
/// caller, so the scalar coercions PHP applies to arguments outside
/// `strict_types` do not make a `string` return satisfy `bool`.
#[test]
fn callable_spec_return_type_is_not_coerced_without_strict_types() {
    let php = r#"<?php
namespace App;

/** @param callable(int): bool $callback */
function takesPredicate(callable $callback): void {}

takesPredicate(static fn (int $value): string => 'x');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("does not satisfy bool"),
        "got {messages:?}"
    );
}

/// A `static` return type needs the class context the compatibility layer
/// deliberately does not guess at, and a covariant one is not a mismatch.
#[test]
fn callable_spec_accepts_a_covariant_or_relative_closure_return_type() {
    let php = r#"<?php
namespace App;

class Animal {}
class Cat extends Animal {}

class Shelter
{
    /** @param callable(int): Animal $factory */
    public function register(callable $factory): void {}

    /** @param callable(int): static $factory */
    public function registerSelf(callable $factory): void {}

    public function go(): void {
        $this->register(static fn (int $i): Cat => new Cat());
        $this->registerSelf(fn (int $i): static => $this);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A closure parameter that cannot take the value the `callable(...)`
/// spelling promises to pass fails on the first call.
#[test]
fn callable_spec_rejects_a_closure_whose_parameter_cannot_take_the_passed_value() {
    let php = r#"<?php
declare(strict_types=1);

namespace App;

/** @param callable(int): string $callback */
function takesIntCallback(callable $callback): void {}

takesIntCallback(static fn (string $value): string => $value);
takesIntCallback(static function (int $key, string $value): string { return $value; });
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("parameter 1 accepts string, but is passed int"),
        "{messages:?}"
    );
}

/// A `range()` of integer bounds passed straight into `array_map()` hands
/// the callback ints, so an `int` closure parameter takes them, and a
/// character range hands it strings.
#[test]
fn array_map_over_an_integer_range_accepts_an_int_callback() {
    let php = r#"<?php
declare(strict_types=1);

namespace Repro;

final class RangeInt
{
    /** @return list<string> */
    public function labels(int $n): array
    {
        return \array_map(static fn (int $i): string => (string) $i, \range(1, $n));
    }

    /** @return list<int> */
    public function evens(int $n): array
    {
        return \array_values(\array_filter(\range(0, $n, 2), static fn (int $i): bool => $i > 0));
    }

    /** @return list<string> */
    public function lastFirst(int $n): array
    {
        return \array_map(static fn (int $i): string => (string) $i, \range($n - 1, 0));
    }

    /** @return list<string> */
    public function letters(): array
    {
        return \array_map(static fn (string $c): string => \strtoupper($c), \range('a', 'e'));
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A fractional bound or step makes every element of the range a float,
/// which an `int` callback parameter cannot take under strict types.
#[test]
fn array_map_over_a_fractional_range_rejects_an_int_callback() {
    let php = r#"<?php
declare(strict_types=1);

namespace Repro;

function floats(): void
{
    \array_map(static fn (int $i): int => $i, \range(0.0, 1.0));
    \array_map(static fn (int $i): int => $i, \range(0, 1, 0.25));
    \array_map(static fn (int $i): int => $i, \range(1, 2.5));
    \array_map(static fn (float $f): float => $f, \range(0, 1, 0.25));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    for passed in ["0.0|1.0", "0.0|0.25|0.5|0.75|1.0", "1.0|2.0"] {
        let expected = format!("parameter 1 accepts int, but is passed {passed})");
        assert!(
            messages.iter().any(|m| m.contains(&expected)),
            "{messages:?}"
        );
    }
}

/// A quotient is a float unless it comes out even, so a range up to one
/// may hand the callback floats, whatever its other bound is.
#[test]
fn array_map_over_a_range_up_to_a_quotient_rejects_an_int_callback() {
    let php = r#"<?php
declare(strict_types=1);

namespace Repro;

function halves(int $n): void
{
    \array_map(static fn (int $i): int => $i, \range(0, $n / 2));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// Parameters are contravariant: a wider, untyped or surplus-ignoring
/// closure parameter list takes everything the specification passes.
#[test]
fn callable_spec_accepts_a_closure_with_wider_or_untyped_parameters() {
    let php = r#"<?php
namespace App;

class Animal {}
class Cat extends Animal {}

/** @param callable(Cat, int): void $callback */
function takesCatCallback(callable $callback): void {}

/** @param callable(int ...): void $callback */
function takesInts(callable $callback): void {}

takesCatCallback(static fn (Animal $a, int|string $i): null => null);
takesCatCallback(static fn ($a, $i) => null);
takesCatCallback(static fn (Cat $c) => null);
takesCatCallback(static fn (Animal $a, int ...$rest) => null);
takesCatCallback(strlen(...));
takesInts(static fn (int ...$is) => null);
takesInts(static fn (int $a, ?int $b = null) => null);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A variadic specification parameter fills every closure parameter from
/// its position on, so each of them has to take it.
#[test]
fn callable_spec_checks_every_parameter_a_variadic_fills() {
    let php = r#"<?php
declare(strict_types=1);

namespace App;

/** @param callable(int ...): void $callback */
function takesInts(callable $callback): void {}

takesInts(static fn (int $a, string $b) => null);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("parameter 2 accepts string, but is passed int"),
        "{messages:?}"
    );
}

/// `@param` tags that name the arguments a `...$args` collects describe them
/// in order, not from the variadic's second argument on.  They name no
/// parameter of the signature, so no argument is held to them.
#[test]
fn documented_parameters_of_a_variadic_describe_its_leading_arguments() {
    let php = r#"<?php
/**
 * @param string|object $event
 * @param mixed $payload
 * @param bool $halt
 * @return array|null
 */
function event(...$args) {}
/**
 * @param string $name
 * @param callable(int): void $callback
 */
function listen(...$args): void {}
function takesArray(array $value): void {}

event('orders.created', ['id' => 1]);
event('orders.created', ['id' => 1], true, 5);
event(['id' => 1]);
listen('orders.created', function ($id) { takesArray($id); });
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages, ["Argument 1 ($value) expects array, got int"]);
}

/// An argument such a tag names is still one the variadic collects: a tag
/// the native hint contradicts, left over from a rename, does not retype it,
/// and neither does one left over from a parameter ahead of the variadic.
#[test]
fn a_documented_leading_argument_keeps_the_hint_of_the_variadic() {
    let php = r#"<?php
class Foo {}
class Bar {}
/** @param string[] $values */
function stale(string ...$items): void {}
/** @param Foo $first */
function narrowed(Foo|Bar ...$items): void {}
/**
 * @param callable $function
 * @param mixed ...$args
 */
function renamed(callable $callback, ...$args): void {}
/**
 * @param callable $callback
 * @param int $count
 */
function tagged(callable $callback, ...$args): void {}

stale('a', 'b');
renamed('trim', 1, 2);
tagged('trim', 1, 'x');
tagged('trim', 'x');
narrowed(new Foo(), new Bar());
narrowed(new Bar());
narrowed('x');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages, ["Argument 1 ($first) expects Foo|Bar, got 'x'"]);
}

/// The `...$args` of an override collects every argument, so what the parent
/// documents about its first one does not describe them all.
#[test]
fn a_variadic_override_does_not_take_the_type_of_one_parent_parameter() {
    let php = r#"<?php
class Foo {}
class Bar {}
class Base {
    /** @param Foo $first */
    public function documented(...$args): void {}
    /**
     * @param Foo $a
     * @param Bar $b
     */
    public function listed($a, $b): void {}
    /** @param Foo ...$args */
    public function same(...$args): void {}
}
class Child extends Base {
    public function documented(...$args): void {}
    public function listed(...$args): void {}
    public function same(...$args): void {}
}
function test(Child $child): void {
    $child->documented(new Foo(), 'x');
    $child->listed(new Foo(), new Bar());
    $child->same(new Foo(), new Bar());
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages, ["Argument 2 ($args) expects Foo, got Bar"]);
}

/// A template in the specification binds from the closure itself, so the
/// closure's parameter type is the binding rather than a mismatch.
#[test]
fn callable_spec_with_a_template_parameter_accepts_any_closure_parameter() {
    let php = r#"<?php
namespace App;

/**
 * @template T
 * @param callable(T): void $callback
 * @param T $value
 */
function apply(callable $callback, mixed $value): void {}

apply(static fn (string $s) => null, 'a');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A closure parameter's class hint is read against the file's namespace
/// first, as PHP reads it, so it names the same class the specification
/// does rather than a global class of the same short name.
#[test]
fn callable_spec_resolves_a_closure_parameter_hint_in_the_file_namespace() {
    let php = r#"<?php
namespace App;

class Error {}

/**
 * @param list<Error> $errors
 * @param callable(Error, Error): int $compare
 */
function sortErrors(array $errors, callable $compare): void {}

sortErrors([], static fn (Error $a, Error $b): int => 0);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A call proxied through `@mixin` runs on the mixin object, so a
/// `Closure(static)` parameter of the mixin's method hands the closure the
/// mixin class, not the class the call was written on.
#[test]
fn callable_spec_binds_static_in_a_mixin_parameter_to_the_mixin() {
    let php = r#"<?php
namespace App;

class Builder
{
    /**
     * @param \Closure(static): mixed $column
     * @return $this
     */
    public function where(\Closure $column): static { return $this; }
}

/** @mixin Builder */
class Relation
{
    public function __call(string $method, array $args): mixed { return null; }
}

function f(Relation $relation): void {
    $relation->where(function (Builder $query): void {});
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// `array_filter` hands its callback the value, the key, or both depending
/// on the mode, so a callback that fits any of those forms is accepted and
/// one that fits none is not.
#[test]
fn array_filter_accepts_a_callback_for_whichever_mode_it_takes() {
    let php = r#"<?php
declare(strict_types=1);

/** @param array<int, string> $lines */
function f(array $lines): void {
    array_filter($lines, static fn (string $line): bool => $line !== '');
    array_filter($lines, static fn (int $number): bool => $number > 3, ARRAY_FILTER_USE_KEY);
    array_filter($lines, static fn (string $line, int $number): bool => $number > 3, ARRAY_FILTER_USE_BOTH);
    array_filter($lines, static fn (array $nope): bool => true);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("Closure(array)"), "{messages:?}");
}

// ─── Required array-shape keys ──────────────────────────────────────────────

/// An array written out at the call site lists every key it has, so a
/// required shape key that is not among them is genuinely absent.
#[test]
fn array_literal_missing_a_required_shape_key_is_reported() {
    let php = r#"<?php
/** @param array{host: string, port: int} $config */
function takesConfig(array $config): void {}

takesConfig(['host' => 'localhost']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("missing required key 'port'"),
        "got {messages:?}"
    );
}

/// An empty array literal enumerates all (zero) of its keys just as
/// completely as a non-empty one, so every required key is absent.
#[test]
fn empty_array_literal_missing_required_shape_keys_is_reported() {
    let php = r#"<?php
/** @param array{host: string, port: int} $config */
function takesConfig(array $config): void {}

takesConfig([]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("missing required keys 'host', 'port'"),
        "got {messages:?}"
    );
}

#[test]
fn array_literal_missing_several_required_shape_keys_names_all_of_them() {
    let php = r#"<?php
/** @param array{host: string, port: int, user: string} $config */
function takesConfig(array $config): void {}

takesConfig(['port' => 3306]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("missing required keys 'host', 'user'"),
        "got {messages:?}"
    );
}

/// Key order is irrelevant, extra keys are harmless, and an optional key
/// is by definition not required.
#[test]
fn array_literal_satisfying_a_shape_is_not_reported() {
    let php = r#"<?php
/** @param array{host: string, port: int} $config */
function takesConfig(array $config): void {}

/** @param array{host: string, port?: int} $config */
function takesOptional(array $config): void {}

takesConfig(['host' => 'localhost', 'port' => 3306]);
takesConfig(['port' => 3306, 'host' => 'localhost']);
takesOptional(['host' => 'localhost']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A shape written positionally holds the same keys as one written with
/// the indices spelled out.
#[test]
fn positional_shape_entries_count_as_their_index() {
    let php = r#"<?php
/** @param array{0: string, 1: string} $pair */
function takesPair(array $pair): void {}

takesPair(['a', 'b']);
takesPair([0 => 'a', 1 => 'b']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A variable's sealed shape lists every key the value has, whether the
/// shape came from a literal one assignment ago, from a declared type, or
/// from one of those with a key `unset()`.
#[test]
fn a_variable_whose_sealed_shape_lacks_a_required_key_is_reported() {
    let php = r#"<?php
/** @param array{host: string, port: int} $config */
function takesConfig(array $config): void {}

/** @param array{host: string, port: int} $config */
function withoutPort(array $config): void {
    unset($config['port']);
    takesConfig($config);
}

function emptyConfig(): void {
    $config = [];
    takesConfig($config);
}

$partial = ['host' => 'localhost'];
takesConfig($partial);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    assert!(
        messages[0].contains("missing required key 'port'"),
        "got {messages:?}"
    );
    assert!(
        messages[1].contains("missing required keys 'host', 'port'"),
        "got {messages:?}"
    );
    assert!(
        messages[2].contains("missing required key 'port'"),
        "got {messages:?}"
    );
}

/// A key `unset()` and written again is back, and removing a key the
/// parameter does not ask for leaves the ones it does.
#[test]
fn a_variable_that_still_holds_the_required_keys_after_unset_stays_silent() {
    let php = r#"<?php
/** @param array{host: string} $config */
function takesConfig(array $config): void {}

/** @param array{host: string, port: int} $config */
function withoutPort(array $config): void {
    unset($config['port']);
    takesConfig($config);
}

/** @param array{host: string} $config */
function rewritten(array $config): void {
    unset($config['host']);
    $config['host'] = 'localhost';
    takesConfig($config);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A key written into a value whose keys are not all known (a plain
/// `array`, an untyped parameter) joins the keys that value already had,
/// one of which may be the one the parameter asks for. A key assigned on
/// only some paths is optional, which is not reported as missing.
#[test]
fn a_shape_that_may_hold_more_keys_stays_silent() {
    let php = r#"<?php
/** @param array{host: string, port: int} $config */
function takesConfig(array $config): void {}

function build(bool $withPort): array {
    $config = ['host' => 'localhost'];
    if ($withPort) {
        $config['port'] = 3306;
    }
    return $config;
}

function typed(array $config): void {
    $config['host'] = 'localhost';
    takesConfig($config);
}

function untyped($config): void {
    $config['host'] = 'localhost';
    takesConfig($config);
}

function spread(array $more): void {
    $config = ['host' => 'localhost', ...$more];
    takesConfig($config);
}

takesConfig(build(true));
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A key spelled as anything but a literal, or spread in from another
/// array, leaves keys we cannot read — so the literal is no longer a
/// complete account of what it holds.
#[test]
fn a_literal_with_keys_we_cannot_read_stays_silent() {
    let php = r#"<?php
const PORT_KEY = 'port';

/** @param array{host: string, port: int} $config */
function takesConfig(array $config): void {}

takesConfig(['host' => 'localhost', PORT_KEY => 3306]);
takesConfig(['host' => 'localhost', ...['port' => 3306]]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ─── Unsealed array shapes ──────────────────────────────────────────────────

/// `array{foo: int, ...}` lists `foo`, so an array literal that does not
/// have it is short of a required key, the same as for the sealed spelling.
#[test]
fn array_literal_missing_a_key_an_unsealed_shape_lists_is_reported() {
    let php = r#"<?php
/** @param array{foo: int, ...} $shape */
function take(array $shape): void {}

take(['buz' => 42.0]);
take([]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("missing required key 'foo'")),
        "got {messages:?}"
    );
}

#[test]
fn array_literal_with_the_wrong_value_for_a_key_an_unsealed_shape_lists_is_reported() {
    let php = r#"<?php
/** @param array{foo: int, ...} $shape */
function take(array $shape): void {}

take(['foo' => 'one']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        !messages[0].contains("missing required"),
        "the key is there, only its value is wrong: {messages:?}"
    );
}

/// What an unsealed shape does not list is exactly what its `...` is for,
/// and an optional key is not required in the first place.
#[test]
fn array_literal_satisfying_an_unsealed_shape_is_not_reported() {
    let php = r#"<?php
/** @param array{foo: int, ...} $shape */
function take(array $shape): void {}

/** @param array{foo?: int, ...} $shape */
function takeOptional(array $shape): void {}

take(['foo' => 1]);
take(['foo' => 1, 'bar' => 'anything', 7 => null]);
takeOptional([]);
takeOptional(['bar' => 1]);
takeOptional(['foo' => 1]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The positional entries of an unsealed `list{…, ...}` are held to their
/// types like any other listed entry.
#[test]
fn array_literal_with_the_wrong_values_for_an_unsealed_list_is_reported() {
    let php = r#"<?php
/** @param list{string, int, ...} $values */
function takeList(array $values): void {}

takeList([1, 'demo', true]);
takeList(['a', 2, true]);
takeList(['a', 2]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'demo'"), "got {messages:?}");
}

/// A literal that does not even start the list is short of the entries the
/// list shape names, and its `...` does not make up for them.
#[test]
fn array_literal_missing_the_entries_an_unsealed_list_lists_is_reported() {
    let php = r#"<?php
/** @param list{string, ...} $values */
function takeList(array $values): void {}

takeList([]);
takeList(['name' => 'x']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages[0].contains("missing required key '0'"),
        "got {messages:?}"
    );
}

/// The entries an unsealed shape does not list have to be the kind its
/// `...<K, V>` names. They are never coerced to fit, though the file is not
/// `strict_types`, since PHP hands the array over as it is.
#[test]
fn entries_an_unsealed_shape_does_not_list_have_to_fit_its_tail() {
    let php = r#"<?php
/** @param array{foo: int, ...<string, string>} $shape */
function takeTail(array $shape): void {}

takeTail(['foo' => 1, 'bar' => 'x']);
takeTail(['foo' => 1, 'bar' => 2]);
takeTail(['foo' => 1, 5 => 'x']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(messages[0].contains("bar: 2"), "got {messages:?}");
    assert!(messages[1].contains("5: 'x'"), "got {messages:?}");
}

#[test]
fn an_unsealed_list_takes_further_entries_of_its_tail_type() {
    let php = r#"<?php
/** @param list{string, ...<string>} $names */
function takeNames(array $names): void {}

takeNames(['a']);
takeNames(['a', 'b', 'c']);
takeNames(['a', 3]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("'a', 3"), "got {messages:?}");
}

/// A variable's sealed shape lists every key the value has, so a key an
/// unsealed parameter shape lists is absent when the shape lacks it. One
/// assigned on only some paths is optional, which is not reported.
#[test]
fn a_variable_missing_a_key_an_unsealed_shape_lists_is_reported() {
    let php = r#"<?php
/** @param array{foo: int, ...} $shape */
function take(array $shape): void {}

function build(bool $withFoo): void {
    $config = ['bar' => 'x'];
    if ($withFoo) {
        $config['foo'] = 1;
    }
    take($config);
}

$partial = ['bar' => 'x'];
take($partial);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("missing required key 'foo'"),
        "got {messages:?}"
    );
}

/// A typed array may hold the entries an unsealed shape requires, though
/// it is no proof that it does, so handing one over is not reported.
#[test]
fn a_typed_array_that_might_hold_the_entries_stays_silent_against_an_unsealed_shape() {
    let php = r#"<?php
/** @param array{foo: int, ...} $shape */
function take(array $shape): void {}

/** @param list{int, ...} $values */
function takeList(array $values): void {}

/**
 * @param array<string, int> $map
 * @param non-empty-array<string, int> $nonEmpty
 * @param list<int> $list
 */
function pass(array $map, array $nonEmpty, array $list): void {
    take($map);
    take($nonEmpty);
    takeList($list);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A function that returns `array{foo: int, ...}` hands over an array whose
/// `foo` is an `int`, which a parameter that lists `foo` otherwise has to
/// agree with, whichever of the two is sealed.
#[test]
fn an_unsealed_argument_is_held_to_the_entries_it_lists() {
    let php = r#"<?php
/** @return array{foo: int, ...} */
function makeOpen(): array { return ['foo' => 1]; }

/** @param array{foo: array<string>} $shape */
function takeSealed(array $shape): void {}

/** @param array{foo: array<string>, ...} $shape */
function takeOpen(array $shape): void {}

/** @param array{foo: int, ...} $shape */
function takeMatching(array $shape): void {}

takeSealed(makeOpen());
takeOpen(makeOpen());
takeMatching(makeOpen());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages[0].contains("expects array{foo: array<string>}"),
        "got {messages:?}"
    );
    assert!(
        messages[1].contains("expects array{foo: array<string>, ...}"),
        "got {messages:?}"
    );
}

/// What an unsealed argument holds beyond the entries it lists has to fit
/// the tail of an unsealed parameter, and a tail that says nothing about
/// its entries does not contradict one that does.
#[test]
fn the_tail_of_an_unsealed_argument_is_held_to_the_tail_of_an_unsealed_parameter() {
    let php = r#"<?php
/** @return array{foo: int, ...<string, int>} */
function makeInts(): array { return ['foo' => 1]; }

/** @return array{foo: int, ...} */
function makeOpen(): array { return ['foo' => 1]; }

/** @param array{foo: int, ...<string, string>} $shape */
function takeStrings(array $shape): void {}

/** @param array{foo: int, ...<string, int>} $shape */
function takeInts(array $shape): void {}

takeStrings(makeInts());
takeStrings(makeOpen());
takeInts(makeInts());
takeInts(makeOpen());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("got array{foo: int, ...<string, int>}"),
        "got {messages:?}"
    );
}

/// An unsealed shape is an array, so an object that merely behaves like
/// one is not accepted for it, the same as for the sealed spelling and
/// unlike a bare `array`.
#[test]
fn an_array_access_object_is_not_an_unsealed_shape() {
    let php = r#"<?php
class Bag implements \ArrayAccess
{
    public function offsetExists(mixed $offset): bool { return true; }
    public function offsetGet(mixed $offset): mixed { return null; }
    public function offsetSet(mixed $offset, mixed $value): void {}
    public function offsetUnset(mixed $offset): void {}
}

/** @param array{foo: int, ...} $shape */
function takeOpen(array $shape): void {}

/** @param array{foo: int} $shape */
function takeSealed(array $shape): void {}

function takeAny(array $any): void {}

takeOpen(new Bag());
takeSealed(new Bag());
takeAny(new Bag());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.ends_with("got Bag") && m.contains("array{foo: int")),
        "got {messages:?}"
    );
}

/// An unsealed shape may be one member of a union, which is judged member
/// by member like any other.
#[test]
fn an_unsealed_shape_inside_a_union_is_held_to_the_entries_it_lists() {
    let php = r#"<?php
/** @param array{foo: int, ...}|null $maybe */
function take(?array $maybe): void {}

take(null);
take(['foo' => 1, 'bar' => true]);
take(['foo' => 'x']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("foo: 'x'"), "got {messages:?}");
}

/// An unsealed argument is held to the entries it lists when it reaches a
/// typed array, as a sealed one is, and not to the plain array it widens to,
/// whose `mixed` tail swallows them.
#[test]
fn an_unsealed_argument_is_held_to_the_entries_it_lists_by_a_typed_array() {
    let php = r#"<?php
/** @return array{foo: string, ...} */
function makeOpen(): array { return ['foo' => 'x']; }

/** @return array{foo: int, ...} */
function makeOpenInts(): array { return ['foo' => 1]; }

/** @param array<string, int> $map */
function takeMap(array $map): void {}

takeMap(makeOpen());
takeMap(['foo' => 'x']);
takeMap(makeOpenInts());
takeMap(['foo' => 1]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages[0].contains("got array{foo: string, ...}"),
        "got {messages:?}"
    );
    assert!(
        messages[1].contains("foo: 'x'"),
        "the literal is reported too, got {messages:?}"
    );
}

/// The keys an unsealed argument lists are held to the key type of the
/// parameter, and so is the key of its tail.
#[test]
fn the_keys_of_an_unsealed_argument_are_held_to_the_key_type_of_a_typed_array() {
    let php = r#"<?php
/** @return array{foo: int, ...} */
function makeOpen(): array { return ['foo' => 1]; }

/** @return array{0: int, ...} */
function makeIntKeyed(): array { return [1]; }

/** @return array{foo: int, ...<string, int>} */
function makeStringTail(): array { return ['foo' => 1]; }

/** @return array{foo: int, ...<int, int>} */
function makeIntTail(): array { return ['foo' => 1]; }

/** @return array{foo: int, ...<array-key, int>} */
function makeAnyKeyTail(): array { return ['foo' => 1]; }

/** @param array<string, int> $map */
function takeStringKeyed(array $map): void {}

/** @param array<int, int> $map */
function takeIntKeyed(array $map): void {}

takeStringKeyed(makeOpen());
takeStringKeyed(makeStringTail());
takeStringKeyed(makeAnyKeyTail());
takeStringKeyed(makeIntKeyed());
takeStringKeyed(makeIntTail());
takeIntKeyed(makeIntKeyed());
takeIntKeyed(makeOpen());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    assert!(
        messages[0].contains("got array{0: int, ...}"),
        "got {messages:?}"
    );
    assert!(
        messages[1].contains("got array{foo: int, ...<int, int>}"),
        "got {messages:?}"
    );
    assert!(
        messages[2].contains("got array{foo: int, ...}"),
        "got {messages:?}"
    );
}

/// What an unsealed argument holds beyond the entries it lists is held to the
/// value type of the parameter as the values of an array are: never coerced
/// to fit, whatever the file's `strict_types`.
#[test]
fn the_tail_of_an_unsealed_argument_is_held_to_the_value_type_of_a_typed_array() {
    let php = r#"<?php
/** @return array{foo: int, ...<string, string>} */
function makeStrings(): array { return ['foo' => 1]; }

/** @return array{foo: int, ...<string, int>} */
function makeInts(): array { return ['foo' => 1]; }

/** @return array{foo: int, ...} */
function makeOpen(): array { return ['foo' => 1]; }

/** @param array<string, int> $map */
function takeInts(array $map): void {}

/** @param array<string, string|int> $map */
function takeBoth(array $map): void {}

/** @param int[] $values */
function takeSlice(array $values): void {}

takeInts(makeStrings());
takeInts(makeInts());
takeInts(makeOpen());
takeBoth(makeStrings());
takeSlice(makeStrings());
takeSlice(makeInts());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("got array{foo: int, ...<string, string>}")),
        "got {messages:?}"
    );
}

/// An unsealed `list{…, ...}` argument is a list, so it satisfies a `list`
/// parameter, while an unsealed shape that lists a string key is not one.
#[test]
fn an_unsealed_argument_is_held_to_the_list_a_typed_array_demands() {
    let php = r#"<?php
/** @return list{string, ...<string>} */
function makeNames(): array { return ['a']; }

/** @return list{int, ...<int>} */
function makeInts(): array { return [1]; }

/** @return array{name: string, ...} */
function makeNamed(): array { return ['name' => 'x']; }

/** @param list<string> $names */
function takeNames(array $names): void {}

takeNames(makeNames());
takeNames(makeInts());
takeNames(makeNamed());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages[0].contains("got list{int, ...<int>}"),
        "got {messages:?}"
    );
    assert!(
        messages[1].contains("got array{name: string, ...}"),
        "got {messages:?}"
    );
}

/// A value that fits the entries an unsealed argument lists is not reported
/// because the rest of its type is unknown.
#[test]
fn an_unsealed_argument_that_fits_a_typed_array_is_not_reported() {
    let php = r#"<?php
/** @return array{foo: int, ...} */
function makeOpen(): array { return ['foo' => 1]; }

/** @return array{foo: int, bar: int, ...<string, int>} */
function makeTwo(): array { return ['foo' => 1, 'bar' => 2]; }

/** @return list{string, ...} */
function makeList(): array { return ['a']; }

/** @param array<string, int> $map */
function takeMap(array $map): void {}

/** @param array<string, int|string> $map */
function takeMixed(array $map): void {}

/** @param non-empty-array<string, int> $map */
function takeNonEmpty(array $map): void {}

/** @param array<array-key, mixed> $map */
function takeAnything(array $map): void {}

function takeBare(array $map): void {}

/** @param list<mixed> $values */
function takeList(array $values): void {}

takeMap(makeOpen());
takeMap(makeTwo());
takeMixed(makeOpen());
takeNonEmpty(makeOpen());
takeNonEmpty(makeTwo());
takeAnything(makeOpen());
takeBare(makeOpen());
takeList(makeList());
takeMap(['foo' => 1, ...makeTwo()]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The listed entries of an unsealed argument are coerced to the value type
/// of the parameter as those of a sealed shape are, so `strict_types`
/// decides whether an `int` entry fits a `string` value type.
#[test]
fn the_listed_entries_of_an_unsealed_argument_follow_strict_types_like_a_sealed_shapes() {
    let lenient = r#"<?php
/** @return array{foo: int} */
function makeSealed(): array { return ['foo' => 1]; }

/** @return array{foo: int, ...} */
function makeOpen(): array { return ['foo' => 1]; }

/** @param array<string, string> $map */
function takeStrings(array $map): void {}

takeStrings(makeSealed());
takeStrings(makeOpen());
"#;
    let messages = messages_with_code(&collect(lenient), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");

    let strict = lenient.replacen("<?php\n", "<?php\ndeclare(strict_types=1);\n", 1);
    let messages = messages_with_code(&collect(&strict), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
}

// ─── List order ─────────────────────────────────────────────────────────────

/// `array_is_list()` is `false` for a literal whose keys are written out
/// of order, so it does not hold a `list`, however well its values fit.
#[test]
fn a_literal_with_reversed_keys_does_not_satisfy_a_list() {
    let php = r#"<?php
/** @param list{string, string} $pair */
function takesPair(array $pair): void {}

/** @param list<string> $items */
function takesItems(array $items): void {}

takesPair([1 => 'x', 0 => 'y']);
takesItems([1 => 'x', 0 => 'y']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("keys are not in list order")),
        "got {messages:?}"
    );
    assert!(
        messages[0].contains("expects list{string, string}"),
        "the parameter is reported as the list shape it was written as, got {messages:?}"
    );
}

/// A literal whose keys are gapped or named is no more a list than a
/// reversed one is.
#[test]
fn a_literal_with_gapped_or_named_keys_does_not_satisfy_a_list() {
    let php = r#"<?php
/** @param list<string> $items */
function takesItems(array $items): void {}

takesItems([0 => 'x', 2 => 'y']);
takesItems(['first' => 'x', 'second' => 'y']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
}

/// Keys written out in list order hold a list, and so does a literal
/// written without keys at all.
#[test]
fn a_literal_whose_keys_are_in_list_order_satisfies_a_list() {
    let php = r#"<?php
/** @param list{string, string} $pair */
function takesPair(array $pair): void {}

/** @param list<string> $items */
function takesItems(array $items): void {}

takesPair([0 => 'x', 1 => 'y']);
takesPair(['x', 'y']);
takesItems([0 => 'x', 1 => 'y']);
takesItems(['x', 'y']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// An `array{…}` shape makes no promise about the order of its keys, so
/// the same literal satisfies it.
#[test]
fn reversed_keys_still_satisfy_an_array_shape() {
    let php = r#"<?php
/** @param array{string, string} $pair */
function takesPair(array $pair): void {}

takesPair([1 => 'x', 0 => 'y']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A shape inferred from a variable lists the keys we saw assigned in the
/// order we saw them, which is not the order the value's keys are in.
#[test]
fn list_order_stays_silent_for_a_shape_that_did_not_come_from_a_literal() {
    let php = r#"<?php
/** @param list<string> $items */
function takesItems(array $items): void {}

$items = [];
$items[1] = 'x';
$items[0] = 'y';
takesItems($items);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ─── Shape keys spelled as class constants ──────────────────────────────────

/// A docblock keeps a key spelled `Slots::FIRST`, which, when the constant's
/// value cannot be read off its initializer, says nothing about the key it
/// evaluates to, so it is no more a string than an integer. A `Slots::class`
/// key is a class name, which is a string whatever else.
#[test]
fn a_shape_key_spelled_as_a_class_constant_is_not_a_string_to_a_typed_array() {
    let php = r#"<?php
class Slots { const FIRST = UNKNOWN_OFFSET; }

/** @return array{Slots::FIRST: string} */
function byConstant(): array { return ['a']; }

/** @return array{Slots::class: string} */
function byClassName(): array { return ['Slots' => 'a']; }

/** @param array<int, string> $items */
function takeIntKeyed(array $items): void {}

/** @param array<string, string> $items */
function takeStringKeyed(array $items): void {}

takeIntKeyed(byConstant());
takeStringKeyed(byConstant());
takeIntKeyed(byClassName());
takeStringKeyed(byClassName());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("expects array<int, string>, got array{Slots::class: string}"),
        "got {messages:?}"
    );
}

/// A constant that holds an integer or string literal is the key it holds,
/// so `Slots::NAME` and `Slots::AGE` are the `0` and `1` a list wants.
#[test]
fn a_shape_key_spelled_as_a_class_constant_is_the_key_the_constant_holds() {
    let php = r#"<?php
class Base { const INHERITED = 0; }
class Slots extends Base { const NAME = 0; const AGE = 1; const LABEL = 'label'; }

/** @return array{Slots::NAME: string, Slots::AGE: int} */
function row(): array { return ['Ann', 30]; }

/** @return array{Slots::INHERITED: string} */
function inherited(): array { return ['Ann']; }

/** @return array{Slots::LABEL: string} */
function labelled(): array { return ['label' => 'Ann']; }

/** @param list<string|int> $values */
function takeList(array $values): void {}

takeList(row());
takeList(inherited());
takeList(labelled());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("got array{label: string}"),
        "got {messages:?}"
    );
}

// ─── Short ternary ──────────────────────────────────────────────────────────

/// `$x ?: $default` yields `$x` only where `$x` was truthy, so the falsy
/// members of its type are not part of the result.
#[test]
fn a_short_ternary_drops_the_conditions_falsy_members() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function content() { return ''; }

$body = content() ?: '';
useString($body);
useString(content() ?: '');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only the short form yields the condition's own value: a full ternary's
/// then branch contributes every member of its own type.
#[test]
fn a_full_ternary_keeps_its_then_branch_whole() {
    let php = r#"<?php declare(strict_types=1);
function useString(string $value): void {}

/** @return string|false */
function content() { return ''; }

/** @return string|false */
function fallback() { return ''; }

useString(content() ? fallback() : '');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// The condition can be truthy in more than one way, and all of those
/// ways stay in the result.
#[test]
fn a_short_ternary_keeps_every_truthy_member_of_the_condition() {
    let php = r#"<?php
class A { public function a(): void {} }
class B { public function b(): void {} }

function useAOrB(A|B $value): void {}
function useA(A $value): void {}

/** @return A|B|null */
function pick() { return null; }

useAOrB(pick() ?: new A());
useA(pick() ?: new A());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// A full ternary whose condition is the same bare variable as its then
/// branch narrows that branch the same way an `if ($x) { … }` body would:
/// reaching the then branch proves `$x` was truthy, so its falsy members
/// are not part of the result.
#[test]
fn a_full_ternarys_bare_variable_condition_narrows_its_own_then_branch() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function content() { return ''; }

$x = content();
useString($x ? $x : '');
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ─── Docblock refinement of a native union ──────────────────────────────────

/// A docblock may narrow one member of an all-scalar native union: the
/// value reads as `false|string` rather than the declared `bool|string`.
#[test]
fn a_docblock_refines_one_member_of_a_native_scalar_union() {
    let php = r#"<?php
function useInt(int $value): void {}

/**
 * @return false|string
 */
function parseImage(array $fragments): bool|string { return false; }

useInt(parseImage([]));
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("false|string"),
        "the docblock should refine `bool` to `false`, got {messages:?}"
    );
}

/// A docblock describing something the native union does not mention is
/// still ignored: the native hint is the more trustworthy of the two.
#[test]
fn a_docblock_unrelated_to_the_native_union_is_ignored() {
    let php = r#"<?php declare(strict_types=1);
function useString(string $value): void {}

/**
 * @return array<int>
 */
function widen(): bool|string { return ''; }

useString(widen());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("bool|string"),
        "the native union should stand, got {messages:?}"
    );
}

// ─── `!== false` in a truthy branch ─────────────────────────────────────────

/// `if ($x !== false)` rules out `false` for the body, the same way
/// `if ($x !== null)` already rules out `null`.
#[test]
fn a_not_false_check_narrows_inside_the_if_body() {
    let php = r#"<?php
function takesNonEmptyString(string $value): void {}

/** @param non-empty-string|false $value */
function inspect($value): void {
    if ($value !== false) {
        takesNonEmptyString($value);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The whole idiom, end to end: a docblock refines the native union to
/// `false|string` and `!== false` narrows that `false` away.
#[test]
fn a_refined_union_narrows_through_a_not_false_check() {
    let php = r#"<?php
function useString(string $value): void {}

/**
 * @return false|string
 */
function parseImage(array $fragments): bool|string { return false; }

$image = parseImage([]);
if ($image !== false) {
    useString($image);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// `while ($row !== false)` narrows its body the same way, which is the
/// shape every `fgets()`/`fgetcsv()` read loop is written in.
#[test]
fn a_not_false_check_narrows_inside_a_while_body() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$line = readLine();
while ($line !== false) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only `false` is ruled out: a `null` member of the same union survives
/// the check, since `null !== false`.
#[test]
fn a_not_false_check_leaves_null_in_place() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false|null */
function readLine() { return null; }

$line = readLine();
if ($line !== false) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("null"),
        "only false should be narrowed away, got {messages:?}"
    );
}

// ─── `assert()` on an array element ─────────────────────────────────────────

/// `assert($items[0] instanceof Foo)` narrows the element it names, the
/// same way the check narrows it inside an `if`.
#[test]
fn an_assert_narrows_an_array_access_subject() {
    let php = r#"<?php
class Foo { }
class Bar { }
function takesFoo(Foo $f): void {}

/** @param array<int, Foo|Bar> $items */
function run(array $items): void {
    assert($items[0] instanceof Foo);
    takesFoo($items[0]);
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A string key is keyed and narrowed the same way a numeric index is.
#[test]
fn an_assert_narrows_a_string_keyed_array_subject() {
    let php = r#"<?php
class Foo { }
class Bar { }
function takesFoo(Foo $f): void {}

/** @param array{main: Foo|Bar} $items */
function run(array $items): void {
    assert($items['main'] instanceof Foo);
    takesFoo($items['main']);
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only the element the assert names is narrowed: a sibling key keeps
/// the type it was declared with.
#[test]
fn an_assert_on_one_element_leaves_its_siblings_alone() {
    let php = r#"<?php
class Foo { }
class Bar { }
function takesFoo(Foo $f): void {}

/** @param array{a: Foo|Bar, b: Foo|Bar} $items */
function run(array $items): void {
    assert($items['a'] instanceof Foo);
    takesFoo($items['b']);
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

// ─── Benevolent builtins ────────────────────────────────────────────────────

/// `tempnam()` declares `string|false`, but the failure branch fires only
/// when the temp directory itself is broken, so idiomatic PHP passes the
/// result straight on. PHPStan tags these builtins `__benevolent<>` and
/// stops enforcing the branch; PHPantom borrows the same list.
#[test]
fn a_builtin_whose_failure_branch_nobody_checks_is_not_enforced() {
    let php = r#"<?php
function takesString(string $path): void {}

function test(): void {
    $tmp = tempnam(sys_get_temp_dir(), 'x');
    takesString($tmp);
    takesString(tempnam(sys_get_temp_dir(), 'y'));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The leniency is tied to the specific builtins on the list, not to
/// `|false` in general: an ordinary function that can fail is still a
/// function whose failure the caller has to deal with.
#[test]
fn an_ordinary_failure_branch_is_still_enforced() {
    let php = r#"<?php declare(strict_types=1);
function takesString(string $path): void {}

/** @return string|false */
function mightFail() { return false; }

function test(): void {
    $value = mightFail();
    takesString($value);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(
        messages.iter().any(|m| m.contains("false")),
        "expected the `false` branch to still be reported, got {messages:?}"
    );
}

/// `strpos()` is deliberately *not* on the list: its `false` means "not
/// found", which is an answer the caller is expected to read.
#[test]
fn a_failure_branch_that_carries_meaning_is_still_enforced() {
    let php = r#"<?php declare(strict_types=1);
function takesInt(int $offset): void {}

function test(): void {
    $pos = strpos('haystack', 'needle');
    takesInt($pos);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(
        messages.iter().any(|m| m.contains("false")),
        "expected strpos's `false` to still be reported, got {messages:?}"
    );
}

/// Leniency is a diagnostic policy, not a claim about the value: the union
/// stays intact, so a caller that *does* check the failure branch still
/// narrows through it.
#[test]
fn a_benevolent_result_still_narrows_on_an_identity_check() {
    let php = r#"<?php
function takesString(string $path): void {}

function test(): void {
    $tmp = tempnam(sys_get_temp_dir(), 'x');
    if ($tmp === false) {
        return;
    }
    takesString($tmp);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}
/// Rejoining after a branch says nothing about a value neither side
/// touched, so the leniency has to survive the merge. It used to be
/// dropped by the literal collapse the join runs every local through,
/// which meant one unrelated `if` was enough to bring the `|false` back.
#[test]
fn a_benevolent_result_survives_a_branch_merge() {
    let php = r#"<?php
function takesString(string $path): void {}

function afterIf(bool $flag): void {
    $tmp = tempnam(sys_get_temp_dir(), 'x');
    if ($flag) {
        echo 'y';
    }
    takesString($tmp);
}

function afterIfElse(bool $flag): void {
    $tmp = tempnam(sys_get_temp_dir(), 'x');
    if ($flag) {
        echo 'y';
    } else {
        echo 'z';
    }
    takesString($tmp);
}

function afterWhile(bool $flag): void {
    $tmp = tempnam(sys_get_temp_dir(), 'x');
    while ($flag) {
        echo 'y';
    }
    takesString($tmp);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The merge carries the marker only while every side had it: a union the
/// code spelled out itself is still enforced on the other side of an `if`.
#[test]
fn a_spelled_out_failure_branch_survives_a_branch_merge_too() {
    let php = r#"<?php declare(strict_types=1);
function takesString(string $path): void {}

/** @return string|false */
function mightFail() { return false; }

function test(bool $flag): void {
    $value = mightFail();
    if ($flag) {
        echo 'y';
    }
    takesString($value);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(
        messages.iter().any(|m| m.contains("false")),
        "expected the `false` branch to still be reported, got {messages:?}"
    );
}

/// `DOMNode::appendChild()` is benevolent *and* templated
/// (`@return TNode|false`), so the marker has to survive both the template
/// substitution and the union simplification that follow it.
#[test]
fn a_benevolent_return_survives_template_substitution() {
    let php = r#"<?php
function takesNode(DOMNode $n): void {}

class Holder {
    private DOMNode $node;
    public function fill(DOMDocument $dom): void {
        $this->node = $dom->appendChild($dom->createElement('x'));
    }
}

function test(DOMDocument $dom): void {
    takesNode($dom->createElement('y'));
    takesNode($dom->appendChild($dom->createElement('z')));
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut out);
    backend.collect_property_type_diagnostics(uri, php, &mut out);
    let messages: Vec<String> = out
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A read loop advances its own cursor inside the body, so the checked
/// variable is written to below the read.  The read still sees what the
/// loop condition established, not the reassigned type.
#[test]
fn a_while_body_that_reassigns_the_subject_keeps_the_narrowing() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$line = readLine();
while ($line !== false) {
    useString($line);
    $line = readLine();
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The same shape with `null` as the sentinel, which is what an iterator
/// walked by hand (`$node = $node->next()`) looks like.
#[test]
fn a_while_body_that_reassigns_the_subject_keeps_the_null_narrowing() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|null */
function readLine() { return null; }

$line = readLine();
while ($line !== null) {
    useString($line);
    $line = readLine();
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The reassignment is still in force for the statements written *below*
/// it: the widened type comes back once the loop body has advanced past
/// the write.
#[test]
fn a_while_body_reassignment_widens_below_itself() {
    let php = r#"<?php declare(strict_types=1);
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$line = readLine();
while ($line !== false) {
    $line = readLine();
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("string|false"),
        "the read below the reassignment sees the widened type, got {messages:?}"
    );
}

// ─── Assign-and-check in one condition ──────────────────────────────────────

/// `while (($line = fgets($h)) !== false)` assigns and checks in one
/// expression, so the assignment is the subject the check narrows.
#[test]
fn a_condition_assignment_is_narrowed_by_its_own_false_check() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

while (($line = readLine()) !== false) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The bare truthy form of the same loop rules out every falsy value,
/// `false` among them.
#[test]
fn a_bare_truthy_condition_assignment_is_narrowed() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

while ($line = readLine()) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The `null` sentinel is the shape a hand-walked iterator
/// (`while (($node = $node->next()) !== null)`) is written in.
#[test]
fn a_condition_assignment_is_narrowed_by_its_own_null_check() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|null */
function readLine() { return null; }

while (($line = readLine()) !== null) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// An `if` with the same shape narrows its body the same way.
#[test]
fn an_if_condition_assignment_is_narrowed_by_its_own_false_check() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

if (($line = readLine()) !== false) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only the sentinel the check names is ruled out: `null` survives a
/// `!== false` check on an assignment that could produce it.
#[test]
fn a_condition_assignment_keeps_the_members_its_check_leaves() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false|null */
function readLine() { return null; }

if (($line = readLine()) !== false) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("null"),
        "only false should be narrowed away, got {messages:?}"
    );
}

// ─── A `for` condition narrows like `while`'s does ──────────────────────────

/// A `for` loop's condition narrows its body the same way `while`'s does:
/// the sentinel a sentinel check rules out doesn't survive into the body.
#[test]
fn a_for_condition_narrows_inside_the_body() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$line = readLine();
for (; $line !== false; $line = readLine()) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The assign-and-check shape (`for (; ($row = fgetcsv($h)) !== false; )`)
/// narrows the same way a `while` with the same condition does.
#[test]
fn a_for_condition_assignment_is_narrowed_by_its_own_false_check() {
    let php = r#"<?php
function useCsvRow(array $row): void {}

/** @return array|false */
function readRow() { return false; }

for (; ($row = readRow()) !== false; ) {
    useCsvRow($row);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only the sentinel the check names is ruled out: `null` survives a
/// `!== false` check in a `for` condition the same way it does in a `while`.
#[test]
fn a_for_condition_leaves_null_in_place() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false|null */
function readLine() { return null; }

$line = readLine();
for (; $line !== false; $line = readLine()) {
    useString($line);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("null"),
        "only false should be narrowed away, got {messages:?}"
    );
}

// ─── `assert()` narrows the way its `if` equivalent does ────────────────────

/// The defensive idiom guarding a `T|false` return: `assert()` proves its
/// argument for everything that follows, so the sentinel is gone by the
/// time the value is used.
#[test]
fn an_assert_rules_out_the_false_it_names() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$line = readLine();
assert($line !== false);
useString($line);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The `null` sentinel is ruled out by the same shape.
#[test]
fn an_assert_rules_out_the_null_it_names() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|null */
function readLine() { return null; }

$line = readLine();
assert($line !== null);
useString($line);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// `filled($row['name'] ?? null)` is about `$row['name']`: the fallback is
/// `null`, which the `!=null|''` of the tag rules out.
#[test]
fn an_assertion_against_null_or_empty_reads_through_a_null_fallback() {
    let php = r#"<?php
/**
 * @phpstan-assert-if-true !=null|'' $value
 * @phpstan-assert-if-false !=numeric|bool $value
 */
function filled(mixed $value): bool { return true; }
/** @phpstan-assert-if-false !=null|'' $value */
function blank(mixed $value): bool { return false; }
function take(string $s): void {}
/** @param array<string, ?string>|null $row */
function test(?array $row, string $key): void {
    if (filled($row['name'] ?? null)) {
        take($row['name']);
    }
    if (filled($row[$key] ?? null)) {
        take($row[$key]);
    }
    if (!blank($row['title'] ?? null)) {
        take($row['title']);
    } else {
        take($row['title'] ?? null);
    }
    if (filled($row['a'] ?? 'x')) {
        take($row['a'] ?? null);
    }
}
"#;
    let diags = collect_slow(php);
    let lines: Vec<u32> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(s)) if s == "type_mismatch_argument"))
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, [20, 23], "got: {diags:?}");
}

/// A type-guard call inside the assert narrows just as it would inside an
/// `if`.
#[test]
fn an_assert_applies_a_type_guard_call() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|int */
function readLine() { return 1; }

$line = readLine();
assert(is_string($line));
useString($line);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// An `&&` chain proves each of its operands, so both subjects narrow.
#[test]
fn an_assert_applies_every_operand_of_an_and_chain() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$first = readLine();
$second = readLine();
assert($first !== false && $second !== false);
useString($first);
useString($second);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The fully-qualified spelling a namespaced file uses reaches the same
/// narrowing.
#[test]
fn a_fully_qualified_assert_narrows_too() {
    let php = r#"<?php
namespace App;

function useString(string $value): void {}

/** @return string|false */
function readLine() { return false; }

$line = readLine();
\assert($line !== false);
useString($line);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Only the sentinel the assert names is ruled out: `null` survives an
/// `assert($x !== false)`.
#[test]
fn an_assert_keeps_the_members_it_does_not_name() {
    let php = r#"<?php
function useString(string $value): void {}

/** @return string|false|null */
function readLine() { return null; }

$line = readLine();
assert($line !== false);
useString($line);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("null"),
        "only false should be narrowed away, got {messages:?}"
    );
}

// ─── Builtins whose return type depends on an argument ──────────────────────

/// `preg_replace`/`str_replace` are declared with the flat union of both of
/// their overloads, but a string subject can only come back as a string, so
/// the result satisfies a `string` parameter.
#[test]
fn a_replace_on_a_string_subject_is_a_string() {
    let php = r#"<?php
function useString(string $value): void {}

function test(string $text): void {
    useString(preg_replace('/a/', 'b', $text) ?? '');
    useString(str_replace('a', 'b', $text));
    useString(substr_replace($text, 'b', 0, 1));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The same conditional decides a direct `return`, not just an argument:
/// a `string`-typed parameter fed straight into `str_replace()` and
/// returned still satisfies a `string` return type.
#[test]
fn a_replace_on_a_string_subject_satisfies_a_string_return_type() {
    let php = r#"<?php
function relative(string $filename): string
{
    return str_replace('\\', '/', $filename);
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_return_type_diagnostics(uri, php, &mut out);
    assert!(out.is_empty(), "got {out:?}");
}

/// The array branch is still enforced: an array subject returns an array,
/// which no `string` parameter accepts.
#[test]
fn a_replace_on_an_array_subject_is_not_a_string() {
    let php = r#"<?php
function useString(string $value): void {}

/** @param list<string> $lines */
function test(array $lines): void {
    useString(str_replace('a', 'b', $lines));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// A subject whose type is unknown comes back as whatever shape it was, so
/// the result is not checked against the string or array the next call
/// expects, nor against the subject of a replace it is fed back into.
#[test]
fn a_replace_on_a_subject_of_unknown_type_is_not_enforced() {
    let php = r#"<?php
function useString(string $value): void {}

function test($untyped, mixed $anything, $row): void {
    $collapsed = trim(preg_replace('/[\r\n]+/', ' ', $untyped));
    $twice = preg_replace('/\s+/', ' ', preg_replace('/[\r\n]+/', ' ', $untyped));
    useString($twice);
    $once = preg_replace('/[\r\n]+/', ' ', $untyped);
    $again = preg_replace('/\s+/', ' ', $once);
    useString($again);
    useString(str_replace('a', 'b', $anything));
    useString(substr_replace($row->name, 'b', 0, 1));
    useString(preg_replace_callback('/a/', fn (array $m): string => 'b', $anything));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A string subject still reports the `null` that `preg_replace` returns on
/// a PCRE error: only a subject of unknown type relaxes the check.
#[test]
fn a_preg_replace_on_a_string_subject_keeps_its_error_branch() {
    let php = r#"<?php
function useString(string $value): void {}

function test(string $text): void {
    useString(preg_replace('/a/', 'b', $text));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("null does not satisfy string"),
        "got {messages:?}"
    );
}

/// `json_encode()` is declared `string|false`, but `JSON_THROW_ON_ERROR`
/// raises a `JsonException` instead of returning `false`, so the result
/// satisfies a `string` parameter.
#[test]
fn json_encode_with_throw_on_error_is_a_string() {
    let php = r#"<?php
function useString(string $value): void {}

function test(mixed $value): void {
    useString(json_encode($value, JSON_THROW_ON_ERROR));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The flag is still the flag when it is reached through a constant: one that
/// aliases it, one that ORs it with another, and a local variable holding such
/// a mask.
#[test]
fn json_encode_reads_throw_on_error_through_a_constant() {
    let php = r#"<?php
function useString(string $value): void {}

const ENCODE_FLAGS = JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR;

class Encoder {
    const FLAGS = JSON_THROW_ON_ERROR;

    public function test(mixed $value, int $options): void {
        useString(json_encode($value, self::FLAGS));
        useString(json_encode($value, ENCODE_FLAGS));
        useString(json_encode($value, $options | self::FLAGS));
        $mask = JSON_UNESCAPED_SLASHES | self::FLAGS;
        useString(json_encode($value, $mask));
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A declared type on the constant (PHP 8.3 typed class constants) does not
/// hide the value behind it: `const int FLAGS = …` still folds to the mask its
/// initialiser computes.
#[test]
fn json_encode_reads_throw_on_error_through_a_typed_constant() {
    let php = r#"<?php
function useString(string $value): void {}

class Encoder {
    private const int DEFAULT_OPTIONS = JSON_HEX_TAG | JSON_THROW_ON_ERROR;
    private const int ALIAS = self::DEFAULT_OPTIONS;

    public function test(mixed $value, int $options): void {
        useString(json_encode($value, self::DEFAULT_OPTIONS));
        useString(json_encode($value, self::ALIAS));
        useString(json_encode($value, $options | self::DEFAULT_OPTIONS));
        $mask = JSON_UNESCAPED_SLASHES | self::DEFAULT_OPTIONS;
        useString(json_encode($value, $mask));
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// `class_implements()` only returns `false` for a class that cannot be
/// loaded, so a class-string checked with `class_exists()` is not reported for
/// the `false` branch.
#[test]
fn class_implements_on_an_existing_class_satisfies_an_array_parameter() {
    let php = r#"<?php
interface Marker {}

function test(mixed $class, object $instance): void {
    if (is_string($class) && class_exists($class) && in_array(Marker::class, class_implements($class), true)) {}
    if (in_array(Marker::class, class_implements(Marker::class), true)) {}
    if (in_array(Marker::class, class_implements($instance), true)) {}
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A `filter_var()` result checked against `false` is an `int`, so writing
/// through it keeps an `array<int, string>` keyed by `int`.
#[test]
fn filter_var_int_key_keeps_the_array_key_type() {
    let php = r#"<?php
/**
 * @param array<int, string> $texts
 * @return array<int, string>
 */
function test(array $texts, mixed $raw): array {
    $id = filter_var($raw, FILTER_VALIDATE_INT, ['options' => ['min_range' => 1]]);
    if ($id !== false) {
        $texts[$id] = 'x';
    }
    return $texts;
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///test.php";
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_return_type_diagnostics(uri, php, &mut out);
    assert!(out.is_empty(), "got {out:?}");
}

/// The shape the typed-constant report was filed against: a declared `string`
/// says the constant may hold any string, while the initialiser says which one
/// it does hold. A parameter that accepts only some of them tells the two
/// apart, and the one that is not among them is what gets reported.
#[test]
fn a_typed_string_constant_keeps_the_literal_it_holds() {
    let php = r#"<?php
/** @param 'ZeroSSL'|'LetsEncrypt' $provider */
function useProvider(string $provider): void {}

class SiteCertificate {
    final public const string ZERO_SSL = 'ZeroSSL';
    final public const string SELF_SIGNED = 'SelfSigned';
}

function test(): void {
    useProvider(SiteCertificate::ZERO_SSL);
    useProvider(SiteCertificate::SELF_SIGNED);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("'SelfSigned'"),
        "the value the constant holds is what the message names, got {messages:?}"
    );
}

/// A constant defined in terms of itself has no value to fold, and folding it
/// must terminate rather than chase the cycle.
#[test]
fn a_cyclic_constant_leaves_the_declared_union() {
    let php = r#"<?php declare(strict_types=1);
function useString(string $value): void {}

class Encoder {
    const A = self::B;
    const B = self::A;

    public function test(mixed $value): void {
        useString(json_encode($value, self::A));
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("false"),
        "the failure branch stands when the flag cannot be read, got {messages:?}"
    );
}

/// Without the flag the failure branch is real and still reported.
#[test]
fn json_encode_without_throw_on_error_may_be_false() {
    let php = r#"<?php declare(strict_types=1);
function useString(string $value): void {}

function test(mixed $value): void {
    useString(json_encode($value));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("false"),
        "the failure branch is what is reported, got {messages:?}"
    );
}

// ─── instanceof narrowing drops the non-class union members ─────────────────

/// A conditional return type resolves to a single entry whose class is
/// the object member and whose type string is the whole union, so an
/// `instanceof` guard has to narrow the type string too — otherwise the
/// array member is still judged against the parameter at the call site.
#[test]
fn instanceof_guard_clause_drops_the_array_member_of_a_union_return_type() {
    let php = r#"<?php
class UploadedFile {}

class Request {
    /** @return UploadedFile|array<UploadedFile>|null */
    public function file(string $key) {}
}

class ImageService {
    public function store(UploadedFile $file): void {}
}

function upload(Request $request, ImageService $images): void {
    $file = $request->file('image');
    if (!$file instanceof UploadedFile) {
        throw new RuntimeException('missing');
    }
    $images->store($file);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// The same union, narrowed by a plain then-branch rather than a guard
/// clause.  This one reaches the scope through a different narrowing
/// path, so it needs its own coverage.
#[test]
fn instanceof_then_branch_drops_the_array_member_of_a_union_return_type() {
    let php = r#"<?php
class UploadedFile {}

class Request {
    /** @return UploadedFile|array<UploadedFile> */
    public function file(string $key) {}
}

class ImageService {
    public function store(UploadedFile $file): void {}
}

function upload(Request $request, ImageService $images): void {
    $file = $request->file('image');
    if ($file instanceof UploadedFile) {
        $images->store($file);
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A declared union splits into one entry per member, which the same
/// narrowing has to reduce to the checked class.
#[test]
fn instanceof_guard_clause_drops_the_array_member_of_a_declared_union() {
    let php = r#"<?php
class UploadedFile {}

class ImageService {
    public function store(UploadedFile $file): void {}
}

function upload(UploadedFile|array|null $file, ImageService $images): void {
    if (!$file instanceof UploadedFile) {
        throw new RuntimeException('missing');
    }
    $images->store($file);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

#[test]
fn instanceof_then_branch_drops_the_array_member_of_a_declared_union() {
    let php = r#"<?php
class UploadedFile {}

class ImageService {
    public function store(UploadedFile $file): void {}
}

function upload(UploadedFile|array|null $file, ImageService $images): void {
    if ($file instanceof UploadedFile) {
        $images->store($file);
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// Narrowing must not overreach: an exclusion (`!$x instanceof Y` in
/// the branch it guards) rules out only that class, so the array member
/// of the union has to survive.
#[test]
fn negated_instanceof_keeps_the_array_member_of_a_union_return_type() {
    let php = r#"<?php
class UploadedFile {}

class Request {
    /** @return UploadedFile|array<UploadedFile> */
    public function file(string $key) {}
}

class ImageService {
    public function store(UploadedFile $file): void {}
}

function upload(Request $request, ImageService $images): void {
    $file = $request->file('image');
    if (!$file instanceof UploadedFile) {
        $images->store($file);
    }
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("array<UploadedFile>"),
        "the array member is what remains, got {messages:?}"
    );
}

// ─── Names reached through a bare namespace import ──────────────────────────

/// A class named through a bare `use App\Support;` (rather than a
/// per-class import) is the same class as the one a `new` expression
/// resolves to, so a template bound from both spellings must collapse to
/// one type rather than union `Support\Pen` with `App\Support\Pen`.
#[test]
fn a_qualified_name_via_a_namespace_import_binds_the_same_template_as_its_fqcn() {
    let backend = create_test_backend();

    let support_uri = "file:///support.php";
    let support = r#"<?php
namespace App\Support;

class Pen {}
class Pencil {}
"#;
    backend.update_ast(support_uri, support);

    let uri = "file:///test.php";
    let php = r#"<?php
namespace App;

use App\Support;

/** @template TValue */
class Reducible
{
    /**
     * @template TInitial
     * @template TReturn
     *
     * @param callable(TInitial|TReturn, TValue): TReturn $callback
     * @param TInitial $initial
     * @return TReturn
     */
    public function reduce(callable $callback, mixed $initial): mixed
    {
        return $initial;
    }
}

/** @var Reducible<Support\Pencil> $reducible */
$reducible = new Reducible();
$reducible->reduce(
    fn (Support\Pen $carry, Support\Pencil $item): Support\Pen => $carry,
    new Support\Pen()
);
"#;
    backend.update_ast(uri, php);
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut diags);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

// ─── By-reference out-parameters are written by the callee ──────────────────

#[test]
fn no_diagnostic_for_by_ref_out_param_with_null_default() {
    // A by-reference parameter that defaults to `null` is an out-parameter:
    // the null says the caller may omit the argument, not that the callee
    // may leave it null. This is the shape every PCRE out-parameter uses
    // (`preg_match(string $p, string $s, ?array &$m = null)`), so reading an
    // offset off `$matches` after the call must not be reported as possibly
    // null.
    let php = r#"<?php
/** @param null|string[] &$matches */
function match_it(string $pattern, string $subject, ?array &$matches = null): int|false
{
    return 0;
}

function consume(string $s): void {
    if (match_it('/(?<unit>\w+)/', $s, $match)) {
        strtolower($match['unit']);
        strtolower($match[0]);
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "by-ref out-param $match should be a non-null array after the call: {diags:?}"
    );
}

#[test]
fn diagnostic_kept_for_nullable_by_ref_param_without_default() {
    // Without a default there is nothing to say the callee writes the
    // argument, so a nullable by-reference parameter stays nullable and the
    // null dereference is still reported.
    let php = r#"<?php
function fill(?string &$out): void
{
}

function consume(): void {
    $value = null;
    fill($value);
    strtolower($value);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "nullable by-ref param without a default should stay nullable: {diags:?}"
    );
}

/// A `key-of<CONSTANT>` operand is resolved against the file's import
/// table and read as an absolute name, not only as a bare one.
#[test]
fn key_of_over_an_imported_constant_types_the_parameter() {
    for operand in ["TABLE", "\\App\\ID_TABLE"] {
        let php = format!(
            r#"<?php
namespace App;

const ID_TABLE = ['immutable' => 1, 'mutable' => 'two'];

use const App\ID_TABLE as TABLE;

function takesInt(int $x): void {{}}

/** @param key-of<{operand}> $key */
function acceptsKey(string $key): void {{
    takesInt($key);
}}
"#
        );
        let messages = messages_with_code(&collect(&php), "type_mismatch_argument");
        assert_eq!(messages.len(), 1, "`{operand}`: got {messages:?}");
        assert!(
            messages[0].contains("'immutable'|'mutable'"),
            "`{operand}`: {messages:?}"
        );
    }
}

/// A `use function` or `use const` import shares no names with classes, so
/// one spelled like a class (case aside) must not answer for it, in a
/// signature or in a body.
#[test]
fn function_and_constant_imports_do_not_claim_a_class_name() {
    for import in [
        "use function Laravel\\Prompts\\table;",
        "use const App\\TABLE;",
    ] {
        let backend = create_test_backend();
        // Declared in another file, so only the namespace can find it.
        backend.update_ast(
            "file:///Table.php",
            "<?php\nnamespace App\\Console;\n\nclass Table {}\nclass Other {}\n",
        );
        let php = format!(
            r#"<?php
namespace App\Console;

{import}

/** @param Table $doc */
function takesTable(Table $native, Table $doc): void {{}}

function run(mixed $m): void {{
    $t = new Table();
    $o = new Other();
    /** @var Table $v */
    $v = $m;
    takesTable($t, $v);
    takesTable($o, $v);
}}
"#
        );
        let messages = messages_with_code(
            &collect_diagnostics_with(&backend, &php, Backend::collect_argument_type_diagnostics),
            "type_mismatch_argument",
        );
        assert_eq!(messages.len(), 1, "`{import}`: got {messages:?}");
        assert!(
            messages[0].contains("expects App\\Console\\Table, got App\\Console\\Other"),
            "`{import}`: {messages:?}"
        );
    }
}

/// PHP class names are case-insensitive, so a type hint spelled in another
/// case than its import still names the imported class.
#[test]
fn type_hint_matches_its_import_case_insensitively() {
    let php = r#"<?php
namespace Lib {
    class Money {}
}

namespace App {
    use Lib\Money;

    class Other {}

    /** @param money $doc */
    function pay(money $native, $doc): void {}

    function run(): void {
        pay(new Money(), new Money());
        pay(new Other(), new Other());
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
}

/// A file may declare several `namespace` blocks. A call in the second
/// block must resolve against that block's namespace, not the first
/// block's, or the callee is never found and the check goes silent.
#[test]
fn second_namespace_block_still_checks_argument_types() {
    let php = r#"<?php
namespace App\Other;

class Marker {}

namespace App;

function takesInt(int $x): void {}

function plain(string $key): void {
    takesInt($key);
}
"#;
    assert_eq!(
        messages_with_code(&collect(php), "type_mismatch_argument"),
        vec!["Argument 1 ($x) expects int, got string"],
        "a call in the second namespace block should still be checked"
    );
}

/// Same file shape, but the callee is a method on a class declared in the
/// second block and the mismatched value comes from a nested call.
#[test]
fn second_namespace_block_checks_method_and_nested_call_arguments() {
    let php = r#"<?php
namespace App\Other;

class Marker {}

namespace App;

function giveString(): string { return "x"; }

class Widget {
    public function takesInt(int $x): void {}
}

function run(): void {
    $w = new Widget();
    $w->takesInt(giveString());
}
"#;
    assert_eq!(
        messages_with_code(&collect(php), "type_mismatch_argument"),
        vec!["Argument 1 ($x) expects int, got string"]
    );
}

// ─── Template bound from an inline call argument ────────────────────────────

/// A template bound from a call argument keeps the `null` arm the callee's
/// return type declares.  The class walk that resolves the argument reports
/// only the classes it can be, so the arm used to be dropped and the
/// substituted return claimed the value could never be null.
#[test]
fn template_bound_from_inline_call_keeps_null_arm() {
    let php = r#"<?php
class Carbon {
    public static function create(int $year): ?Carbon { return null; }
}

/**
 * @template T of Carbon|string|null
 * @param T $date
 * @return T
 */
function passthrough(mixed $date): mixed { return $date; }

function takesCarbon(Carbon $c): void {}

function run(): void {
    takesCarbon(passthrough(Carbon::create(2024)));
}
"#;
    assert_eq!(
        messages_with_code(&collect(php), "type_mismatch_argument"),
        vec!["Argument 1 ($c) expects Carbon, got ?Carbon"],
        "the inline call form should bind `?Carbon`, like the variable form does"
    );
}

/// The same for a non-null alternative: a `Carbon|string` return binds both
/// arms, not just the one backed by a class.
#[test]
fn template_bound_from_inline_call_keeps_scalar_arm() {
    let php = r#"<?php
class Carbon {
    public static function create(int $year): Carbon|string { return "x"; }
}

/**
 * @template T of Carbon|string|null
 * @param T $date
 * @return T
 */
function passthrough(mixed $date): mixed { return $date; }

function takesCarbon(Carbon $c): void {}

function run(): void {
    takesCarbon(passthrough(Carbon::create(2024)));
}
"#;
    assert_eq!(
        messages_with_code(&collect(php), "type_mismatch_argument"),
        vec!["Argument 1 ($c) expects Carbon, got Carbon|string (string does not satisfy Carbon)"]
    );
}

/// A call whose return type names one class and nothing else binds that
/// class alone, with no spurious alternative attached.
#[test]
fn template_bound_from_inline_call_keeps_plain_class() {
    let php = r#"<?php
class Carbon {
    public static function create(int $year): Carbon { return new Carbon(); }
}

/**
 * @template T of Carbon|string|null
 * @param T $date
 * @return T
 */
function passthrough(mixed $date): mixed { return $date; }

function takesCarbon(Carbon $c): void {}

function run(): void {
    takesCarbon(passthrough(Carbon::create(2024)));
}
"#;
    assert_eq!(
        messages_with_code(&collect(php), "type_mismatch_argument"),
        Vec::<String>::new()
    );
}

// ─── Narrowing inside an echoed expression ──────────────────────────────────

#[test]
fn an_echoed_ternary_narrows_its_arms() {
    // Blade compiles every `{{ … }}` to an `echo`, so a template's guards
    // are only honoured if an echoed expression narrows the way an
    // assigned or returned one does.
    let php = r#"<?php
class Text { public static function shout(string $v): string { return $v; } }

function render(?string $c): void {
    echo $c ? Text::shout($c) : '';
}
"#;
    assert_eq!(
        messages_with_code(&collect_slow(php), "type_mismatch_argument"),
        Vec::<String>::new()
    );
}

#[test]
fn an_echoed_short_circuit_chain_narrows_its_right_hand_side() {
    let php = r#"<?php
class Text { public static function shout(string $v): string { return $v; } }

function render(?string $c): void {
    echo $c && Text::shout($c) ? 'yes' : 'no';
}
"#;
    assert_eq!(
        messages_with_code(&collect_slow(php), "type_mismatch_argument"),
        Vec::<String>::new()
    );
}

#[test]
fn an_echoed_type_guard_narrows_the_else_arm() {
    let php = r#"<?php
interface Rule { public function getDescription(): string; }
function out(string $v): string { return $v; }

function render(Rule|string $rule): void {
    echo out(is_string($rule) ? $rule : $rule->getDescription());
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///echoed_type_guard.php";
    backend.update_ast(uri, php);
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri, php, &mut diags);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        Vec::<String>::new()
    );
}

/// A `@return static` method called on an intersection-typed receiver
/// returns the whole intersection: late static binding names the runtime
/// class, which satisfies every member of the intersection, not only the
/// interface that happened to declare the method.
#[test]
fn static_return_keeps_the_receivers_whole_intersection() {
    let php = r#"<?php
interface IfaceA
{
    /** @return static */
    public function filter(): self;
}

interface IfaceB
{
    public function ifaceBMethod(): void;
}

function needsBoth(IfaceA&IfaceB $x): void {}

function test(IfaceA&IfaceB $scope): void
{
    $filtered = $scope->filter();
    needsBoth($filtered);
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "static on an IfaceA&IfaceB receiver should stay IfaceA&IfaceB, got: {msgs:?}"
    );
}

/// `new self(…)` names the enclosing class, and has to keep naming it when
/// its short name is also a global class's: the constructor whose arguments
/// get checked must be the namespaced class's, not `\Error`'s.
#[test]
fn new_self_checks_the_namespaced_classs_own_constructor() {
    let php = r#"<?php
namespace {
    class Error
    {
        public function __construct(string $message = '', int $code = 0) {}
    }
}

namespace App {
    class Error
    {
        public function __construct(private string $message, private ?int $line = null) {}

        public function changeLine(?int $line): self
        {
            return new self($this->message, $line);
        }
    }
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "new self() must check App\\Error::__construct, not \\Error's, got: {msgs:?}"
    );
}

/// An unqualified class name in an inline `/** @var */` resolves against the
/// current namespace first, exactly like the same name in a `@param` tag.  A
/// name that also exists globally (`Error`, `Exception`, …) must not silently
/// switch meaning between the two spellings.
#[test]
fn inline_var_resolves_an_unqualified_name_against_the_current_namespace() {
    let php = r#"<?php
namespace {
    class Error {}
}

namespace App\Sub {
    class Error {}

    class Take
    {
        /** @param list<Error> $e */
        public function take(array $e): void {}
    }

    class Probe
    {
        public function run(Take $t): void
        {
            /** @var list<Error> $errors */
            $errors = [];
            $t->take($errors);
        }
    }
}
"#;
    let msgs = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "inline @var list<Error> must mean App\\Sub\\Error, got: {msgs:?}"
    );
}

/// The cross-file shape of the same thing, from `phpstan-src`: the
/// namespace's own `Error` lives in another file and the colliding one is a
/// stub, so neither is among the classes parsed out of the file being
/// analysed.
#[test]
fn inline_var_prefers_the_namespaces_own_class_over_a_stub_of_that_name() {
    use phpantom_lsp::Backend;
    use std::collections::HashMap;

    let files = [
        (
            "src/Analyser/Error.php",
            r#"<?php
namespace PHPStan\Analyser;

class Error {}
"#,
        ),
        (
            "src/Analyser/Analyser.php",
            r#"<?php
namespace PHPStan\Analyser;

class Analyser
{
    /** @param list<Error> $errors */
    public function report(array $errors): void {}

    public function run(): void
    {
        /** @var list<Error> $errors */
        $errors = [];
        $this->report($errors);
    }
}
"#,
        ),
    ];

    let dir = tempfile::tempdir().expect("failed to create temp dir");
    std::fs::write(
        dir.path().join("composer.json"),
        r#"{"autoload":{"psr-4":{"PHPStan\\":"src/"}}}"#,
    )
    .expect("failed to write composer.json");
    for (rel_path, content) in &files {
        let full = dir.path().join(rel_path);
        std::fs::create_dir_all(full.parent().unwrap()).expect("failed to create dirs");
        std::fs::write(&full, content).expect("failed to write PHP file");
    }

    let mut stubs: HashMap<&'static str, &'static str> = HashMap::new();
    stubs.insert("Error", "<?php\nclass Error {}\n");
    let backend = Backend::new_test_with_stubs(stubs);
    let (mappings, _vendor_dir) = phpantom_lsp::composer::parse_composer_json(dir.path());
    *backend.workspace_root().write() = Some(dir.path().to_path_buf());
    *backend.psr4_mappings().write() = mappings;

    let uri = crate::common::file_uri(&dir.path().join("src/Analyser/Analyser.php"));
    let content = files[1].1;
    backend.update_ast(&uri, content);
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(&uri, content, &mut diags);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "inline @var list<Error> must mean PHPStan\\Analyser\\Error, got: {msgs:?}"
    );
}

// ─── PHP's implicit widenings and imprecise types ───────────────────────────

#[test]
fn a_bounded_int_satisfies_a_float_parameter() {
    let php = r#"<?php
function wantsFloat(float $n): void {}

/** @param int<0, max> $count */
function f(int $count): void {
    wantsFloat($count);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "PHP widens an int to a float on the way in, bounds and all: {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

#[test]
fn a_class_string_satisfies_a_non_empty_string_parameter() {
    let php = r#"<?php
/** @param non-empty-string $s */
function wantsNonEmpty(string $s): void {}

/** @param class-string $c */
function f(string $c): void {
    wantsNonEmpty($c);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "A string that names a class always has content: {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

#[test]
fn an_array_key_satisfies_either_half_of_itself() {
    let php = r#"<?php
function wantsInt(int $i): void {}
function wantsString(string $s): void {}

/** @param array-key $k */
function f($k): void {
    wantsInt($k);
    wantsString($k);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "`array-key` is the key type of an array nobody described, so one \
         half fitting is the whole bargain: {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

#[test]
fn a_bitwise_op_on_untyped_operands_satisfies_a_string_return() {
    let php = r#"<?php
/** @param callable(mixed, mixed): string $cb */
function wantsStringCallback(callable $cb): void {}

function f(): void {
    wantsStringCallback(static fn ($a, $b) => $a & $b);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "`&` over two strings produces a string, and neither operand rules \
         that out: {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

// ─── Arithmetic over a value nobody typed ───────────────────────────────────

#[test]
fn arithmetic_on_an_undescribed_array_element_satisfies_an_int_parameter() {
    let php = r#"<?php declare(strict_types = 1);
function wantsInt(int $i): void {}

function f(array $placeholder): void {
    wantsInt($placeholder['position'] - 1);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "`mixed - 1` is `int` or `float` depending on the value, and nothing \
         about the element rules either out: {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

#[test]
fn arithmetic_chained_through_an_untyped_operand_stays_unenforced() {
    let php = r#"<?php declare(strict_types = 1);
/** @return mixed */
function tagLine() { return null; }

function wantsInt(int $i): void {}

function f(string $s): void {
    $line = tagLine();
    if ($line !== null) {
        wantsInt(strlen($s) + $line - 1);
    }
}
"#;
    assert!(
        !has_type_error(&collect_with_full_stubs(php)),
        "The addition already answered `int|float` for want of a typed \
         operand; the subtraction must not turn that into a promise: {:?}",
        messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument")
    );
}

#[test]
fn arithmetic_on_a_string_operand_is_still_enforced() {
    let php = r#"<?php declare(strict_types = 1);
function wantsInt(int $i): void {}

function f(string $s): void {
    wantsInt($s * 2);
}
"#;
    assert!(
        has_type_error(&collect(php)),
        "A `string` operand is something the code did say, and PHP's answer \
         for it is not an int"
    );
}

#[test]
fn array_sum_over_an_undescribed_array_satisfies_an_int_parameter() {
    let php = r#"<?php declare(strict_types = 1);
function wantsInt(int $i): void {}

function f(array $json): void {
    $peaks = [];
    foreach ($json as $entry) {
        $peaks[] = $entry['memoryUsage'];
    }
    wantsInt(array_sum($peaks));
}
"#;
    assert!(
        !has_type_error(&collect_with_full_stubs(php)),
        "Summing values nobody typed is `int` or `float` by the same rule \
         adding two of them is: {:?}",
        messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument")
    );
}

#[test]
fn array_sum_over_a_float_array_is_still_enforced() {
    let php = r#"<?php declare(strict_types = 1);
function wantsInt(int $i): void {}

/** @param list<float> $prices */
function f(array $prices): void {
    wantsInt(array_sum($prices));
}
"#;
    assert!(
        has_type_error(&collect_with_full_stubs(php)),
        "Every element is a float, so the sum is one too"
    );
}

// ─── A declared `mixed` against a body that disagrees with itself ───────────

#[test]
fn a_declared_mixed_stands_where_the_bodys_returns_disagree() {
    let php = r#"<?php
class Statement {}
interface Schema {}

class Factory
{
    public function build(Statement $statement): void
    {
        $this->process($this->processArgument($statement));
    }

    public function process(Schema $schema): void {}

    /**
     * @param mixed $argument
     * @return mixed
     */
    private function processArgument($argument)
    {
        if ($argument instanceof Statement) {
            return $this->makeSchema();
        } elseif (is_array($argument)) {
            return $argument;
        }

        return $argument;
    }

    private function makeSchema(): Schema
    {
        throw new \RuntimeException();
    }
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "The body can also hand back an array or its own `mixed` argument, \
         so reading it as one of two classes states a narrower answer than \
         the truth: {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

// ─── By-reference out-parameters ────────────────────────────────────────────

/// A file the by-reference passes can read a body out of.
fn collect_with_body(php: &str) -> Vec<Diagnostic> {
    let backend = create_test_backend();
    let uri = "file:///test.php";
    backend
        .open_files()
        .write()
        .insert(uri.to_string(), std::sync::Arc::new(php.to_string()));
    backend.update_ast(uri, php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut out);
    out
}

#[test]
fn a_by_reference_parameter_the_callee_always_assigns_loses_the_null_it_declares() {
    let php = r#"<?php
class Ops
{
    public static function keyFor(object $node, ?string &$key): void
    {
        $key = self::nodeKey($node);
    }

    public static function nodeKey(object $node): string
    {
        return 'k';
    }
}

class Caller
{
    public function run(object $node): string
    {
        Ops::keyFor($node, $key);

        return $this->takesString($key);
    }

    private function takesString(string $s): string
    {
        return $s;
    }
}
"#;
    assert!(
        !has_type_error(&collect_with_body(php)),
        "`keyFor` assigns `$key` on every path, so the `?string` it declares \
         is what may go in, not what comes back out: {:?}",
        messages_with_code(&collect_with_body(php), "type_mismatch_argument")
    );
}

#[test]
fn a_by_reference_parameter_only_one_branch_assigns_keeps_its_declared_null() {
    let php = r#"<?php
class Ops
{
    public static function keyFor(bool $flag, ?string &$key): void
    {
        if ($flag) {
            $key = 'k';
        }
    }
}

class Caller
{
    public function run(bool $flag): string
    {
        Ops::keyFor($flag, $key);

        return $this->takesString($key);
    }

    private function takesString(string $s): string
    {
        return $s;
    }
}
"#;
    assert!(
        has_type_error(&collect_with_body(php)),
        "The other branch leaves `$key` unwritten, so null still reaches the caller"
    );
}

#[test]
fn a_callee_in_a_later_namespace_block_reads_its_names_in_that_namespace() {
    let php = r#"<?php
namespace First {
    class Widget {}
}

namespace Second {
    class Widget {}

    class Ops
    {
        public static function fill(&$out): void
        {
            $out = new Widget();
        }
    }

    class Caller
    {
        public function run(): Widget
        {
            Ops::fill($widget);

            return $this->takesWidget($widget);
        }

        private function takesWidget(Widget $w): Widget
        {
            return $w;
        }
    }
}
"#;
    assert!(
        !has_type_error(&collect_with_body(php)),
        "`fill` sits in the `Second` block, so the `Widget` it assigns is \
         `Second\\Widget`, not the first block's: {:?}",
        messages_with_code(&collect_with_body(php), "type_mismatch_argument")
    );
}

#[test]
fn a_body_that_contradicts_the_declared_out_type_does_not_replace_it() {
    let php = r#"<?php
class Ops
{
    /** @param int &$count */
    public static function count(&$count): void
    {
        $count = 'not an int';
    }
}

class Caller
{
    public function run(): int
    {
        Ops::count($count);

        return $this->takesInt($count);
    }

    private function takesInt(int $i): int
    {
        return $i;
    }
}
"#;
    assert!(
        !has_type_error(&collect_with_body(php)),
        "A reading of the body may sharpen the declaration, never overrule it: {:?}",
        messages_with_code(&collect_with_body(php), "type_mismatch_argument")
    );
}

#[test]
fn the_value_a_by_reference_out_parameter_already_holds_is_not_checked() {
    let php = r#"<?php declare(strict_types = 1);
function collectAll(string $text): void
{
    foreach ([1, 2] as $_) {
        preg_match_all('~(\w+)~', $text, $matches, PREG_OFFSET_CAPTURE);
    }
}
"#;
    assert!(
        !has_type_error(&collect_with_full_stubs(php)),
        "On the second pass `$matches` still holds the offset-capture shape \
         the first left behind, and the declared `?array` describes what \
         `preg_match_all` writes, not what it accepts: {:?}",
        messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument")
    );
}

/// A variable that takes a first-class callable of itself names itself as the
/// callable to resolve, so the resolution has to stop rather than follow the
/// name back to the same assignment forever.
#[test]
fn a_first_class_callable_assigned_from_itself_terminates() {
    let php = r#"<?php
function g($callback, $b) {
    $callback = $callback(...);

    return $callback($b);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "got {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

/// The cycle can be spread over two variables, so stopping only when the
/// callable names the variable the resolution started from is not enough.
#[test]
fn a_first_class_callable_cycle_across_two_variables_terminates() {
    let php = r#"<?php
function g($a, $b, $value) {
    $a = $b(...);
    $b = $a(...);

    return $a($value);
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "got {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

/// Breaking the cycle must not cost a first-class callable chain that does
/// terminate: `$b` still resolves through `$a` to the function it names.
#[test]
fn a_first_class_callable_forwarded_through_another_variable_still_resolves() {
    let php = r#"<?php
function takesInt(int $value): void {}

function g() {
    $a = takesInt(...);
    $b = $a(...);

    $b('not an int');
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

/// A first-class callable or partial application takes the parameters of
/// the call it wraps that its placeholders leave open, so it is checked
/// against a declared closure signature like a closure literal is.
#[test]
fn a_partial_application_is_checked_against_a_closure_signature() {
    let php = r#"<?php
declare(strict_types=1);

final class User {}
final class Repo {
    public function find(int $id, int $tenant): User { return new User(); }
    public function make(int $id, string $class): object { return new User(); }
    public static function named(string $name): User { return new User(); }
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public function echo(mixed $value): mixed { return $value; }
}
function build(string $class): User { return new User(); }

/** @param Closure(string): object $factory */
function useFactory(Closure $factory): void {}

function f(Repo $r): void {
    $make = $r->make(1, ?);
    useFactory($make);
    useFactory($r->make(class: ?, id: 1));
    useFactory(Repo::named(...));
    useFactory(build(...));
    useFactory($r->echo(...));
    useFactory($r->find(...));
    useFactory($r->find(1, ?));
    useFactory($r->make(?, 'x'));
}
"#;
    let diags = collect(php);
    let flagged: Vec<u32> = diags
        .iter()
        .filter(|d| {
            d.code
                .as_ref()
                .is_some_and(|c| matches!(c, Code::String(s) if s == "type_mismatch_argument"))
        })
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(flagged, [27, 28, 29], "got {diags:?}");
}

/// The arguments a partial application binds decide what its closure
/// returns, the way they would for the call it wraps.
#[test]
fn a_partial_application_returns_what_its_bound_arguments_decide() {
    let php = r#"<?php
class User {}
final class Admin extends User {}
final class Repo {
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function make(string $class, int $id): object { return new $class(); }
}

/** @param Closure(int): Admin $factory */
function useAdminFactory(Closure $factory): void {}

function f(Repo $r): void {
    useAdminFactory($r->make(Admin::class, ?));
    useAdminFactory($r->make(User::class, ?));
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("User"), "got {messages:?}");
}

// ── Array shapes against typed arrays and other shapes ──────────────

#[test]
fn a_shape_key_holding_the_wrong_type_is_reported() {
    let php = r#"<?php
declare(strict_types=1);
/** @param array{foo: int} $a */
function f(array $a): void {}
f(['foo' => 'one']);
f(['foo' => 1]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

#[test]
fn a_list_shape_holding_the_wrong_type_is_reported() {
    let php = r#"<?php
declare(strict_types=1);
/** @param list{string} $b */
function f(array $b): void {}
f([null]);
f(['x']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

#[test]
fn an_empty_array_is_not_a_non_empty_list() {
    let php = r#"<?php
declare(strict_types=1);
/** @param non-empty-list<int> $c */
function f(array $c): void {}
/** @param non-empty-array<string, int> $c */
function g(array $c): void {}
f([]);
g([]);
f([1]);
g(['a' => 1]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
}

#[test]
fn a_shape_with_a_string_key_is_not_a_list() {
    let php = r#"<?php
declare(strict_types=1);
/** @param list<string> $d */
function f(array $d): void {}
/** @param array<int, string> $d */
function g(array $d): void {}
/** @param array<string, string> $d */
function h(array $d): void {}
f(['x', 'k' => 'y']);
g(['x', 'k' => 'y']);
h(['x', 'k' => 'y']);
f(['x', 'y']);
g([3 => 'x', 'y']);
h(['k' => 'x']);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
}

#[test]
fn a_shape_with_an_undeclared_key_does_not_satisfy_a_sealed_shape() {
    let php = r#"<?php
declare(strict_types=1);
/** @param array{foo: int} $a */
function f(array $a): void {}
f(['foo' => 1, 'buz' => 'x']);
/** @param array{foo: int, buz: float} $wider */
function g(array $wider): void {
    f($wider);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got {messages:?}");
    assert!(
        messages
            .iter()
            .all(|m| m.contains("(undeclared key 'buz')")),
        "got {messages:?}"
    );
}

#[test]
fn a_key_written_into_a_plain_array_leaves_its_other_keys_open() {
    let php = r#"<?php
declare(strict_types=1);
/** @param array{settings?: string, label?: string} $args */
function add_control(array $args): void {}
/** @param array $args */
function add(string $id, array $args, mixed $default): void {
    $args['settings'] = $id;
    $args['defaultValue'] = $default;
    add_control($args);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

#[test]
fn a_key_written_into_a_plain_array_is_read_back_and_held_to_the_parameter() {
    let php = r#"<?php
declare(strict_types=1);
class Foo {}
function takes_int(int $i): void {}
/** @param array{settings?: string} $args */
function add_control(array $args): void {}
/** @param array<string, string> $map */
function add_map(array $map): void {}
/** @param array $args */
function add(array $args, Foo $foo): void {
    $args['settings'] = $foo;
    takes_int($args['settings']);
    add_control($args);
    add_map($args);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    assert!(messages[0].contains("got Foo"), "got {messages:?}");
    assert!(
        messages[1].contains("got array{settings: Foo, ...}"),
        "got {messages:?}"
    );
    assert!(
        messages[2].contains("got array{settings: Foo, ...}"),
        "got {messages:?}"
    );
}

#[test]
fn a_class_string_key_written_into_a_constant_shape_keeps_its_keys_class_names() {
    let php = r#"<?php
declare(strict_types=1);
namespace App;
class NodeTraverser {}
function takes_int(int $i): void {}
final class Builder {
    private const PAIRS = [NodeTraverser::class => ['a']];
    public function run(string $className): void {
        $pairs = self::PAIRS;
        if (class_exists($className)) {
            $pairs[$className] = ['b'];
        }
        foreach (array_keys($pairs) as $class) {
            new \ReflectionClass($class);
        }
        $a = ['x' => 1];
        if (class_exists($className)) {
            $a[$className] = 2;
        }
        takes_int($a);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("got array{x: 1|2, ...<class-string, 2>}"),
        "got {messages:?}"
    );
}

/// A write below a key the walker cannot name may land on any entry of the
/// shape, but a read of one entry still sees only what that entry held or
/// what the write put there, not every other entry's value.
#[test]
fn a_write_through_a_dynamic_key_keeps_the_other_entries_apart() {
    let php = r#"<?php
declare(strict_types=1);
/** @return list<string> */
function children(array $e): array { return []; }
function merge(array $a, array $b): array { return $a; }

/** @param array $element */
function preRenderLinks($element) {
    $element += ['#links' => [], '#attached' => []];
    foreach (children($element) as $key) {
        if (isset($element[$key]['#links'])) {
            $element['#links'] += $element[$key]['#links'];
            $element[$key]['#printed'] = true;
        }
        if (isset($element[$key]['#attached'])) {
            $element['#attached'] = merge($element['#attached'], $element[$key]['#attached']);
        }
    }
}

function takes_string(string $s): void {}
function shaped(string $key): void {
    $a = ['count' => 1, 'rows' => []];
    $a[$key]['seen'] = true;
    takes_string($a['rows']);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("got array{}|array{seen: true}"),
        "got {messages:?}"
    );
}

/// A write lands in each alternative of a union of a plain `array` and
/// shapes, rather than in the first shape alone with the plain `array`
/// dropped. Here the write goes through a reference into the array.
#[test]
fn a_write_into_an_array_or_shape_union_keeps_the_plain_array() {
    let php = r#"<?php
declare(strict_types=1);
/** @return list<string> */
function children(array $e): array { return []; }
function merge(array $a, array $b): array { return $a; }

/** @param array $element */
function preRenderLinks($element) {
    $element += ['#links' => [], '#attached' => []];
    foreach (children($element) as $key) {
        $child = &$element[$key];
        if (isset($child['#links']) && empty($child['#printed'])) {
            $element['#links'] += $child['#links'];
            $child['#printed'] = TRUE;
        }
        if (isset($child['#attached'])) {
            $element['#attached'] = merge($element['#attached'], $child['#attached']);
        }
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

#[test]
fn a_shape_with_extra_keys_satisfies_an_unsealed_shape() {
    let php = r#"<?php
declare(strict_types=1);
/** @param array{foo: int, ...} $a */
function f(array $a): void {}
f(['foo' => 1, 'buz' => 'x']);
/** @param array{foo: int, buz: float} $wider */
function g(array $wider): void {
    f($wider);
}
"#;
    assert!(!has_type_error(&collect(php)));
}

#[test]
fn a_class_constant_key_matches_the_key_it_evaluates_to_in_a_sealed_shape() {
    let php = r#"<?php
declare(strict_types=1);
final class Slots { public const NAME = 'name'; }
/** @param array{name: string} $a */
function f(array $a): void {}
/** @param array{Slots::NAME: string} $b */
function g(array $b): void {
    f($b);
}
"#;
    assert!(!has_type_error(&collect(php)));
}

// ── A subclass binding its parent's template ────────────────────────

#[test]
fn a_subclass_that_binds_its_parents_template_is_judged_by_the_binding() {
    let php = r#"<?php
declare(strict_types=1);
/** @template T */ class Box {}
/** @extends Box<int> */ final class IntBox extends Box {}
/** @extends Box<string> */ final class StringBox extends Box {}
/** @param Box<string> $box */ function f(Box $box): void {}
f(new IntBox());
f(new StringBox());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

#[test]
fn an_interface_binding_through_implements_is_judged_by_the_binding() {
    let php = r#"<?php
declare(strict_types=1);
/** @template T */ interface Source {}
/**
 * @template T
 * @extends Source<T>
 */
interface Named extends Source {}
/** @implements Named<int> */ final class IntSource implements Named {}
/** @param Source<string> $s */ function f(Source $s): void {}
/** @param Source<int> $s */ function g(Source $s): void {}
f(new IntSource());
g(new IntSource());
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

// ── A template's bound at the call that binds it ────────────────────

#[test]
fn an_argument_outside_a_function_templates_bound_is_reported() {
    let php = r#"<?php
declare(strict_types=1);
/**
 * @template T of array
 * @param T $a
 */
function g($a): void {}
g(1);
g([1]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

#[test]
fn an_argument_outside_a_class_templates_bound_is_reported() {
    let php = r#"<?php
declare(strict_types=1);
/** @template T of array */
final class Collection {
    /** @param T $items */
    public function __construct(public $items) {}
}
new Collection(1);
new Collection([1]);
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
}

#[test]
fn an_enclosing_templates_class_string_satisfies_a_bounded_template() {
    let php = r#"<?php
declare(strict_types=1);
class Node {
    /**
     * @template T of Node
     * @param class-string<T> $type
     * @return T|null
     */
    public function first($type): ?Node {
        return $this->first($type);
    }
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "got {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

#[test]
fn a_bound_check_ignores_templates_another_argument_binds() {
    let php = r#"<?php
declare(strict_types=1);
class Node {}
/**
 * @template TNode of Node
 * @template TValue
 */
interface Collector {}
final class Emitted {
    /**
     * @template TNode of Node
     * @template TValue
     * @param class-string<Collector<TNode, TValue>> $type
     * @param TValue $data
     */
    public function __construct(string $type, mixed $data) {}
}
final class Scope {
    /**
     * @template TNode of Node
     * @template TValue
     * @param class-string<Collector<TNode, TValue>> $type
     * @param TValue $data
     */
    public function emit(string $type, mixed $data): void {
        new Emitted($type, $data);
    }
}
"#;
    assert!(
        !has_type_error(&collect(php)),
        "got {:?}",
        messages_with_code(&collect(php), "type_mismatch_argument")
    );
}

/// The Eloquent builder's `chunk()` hands its callback the collection its
/// `get()` builds, which is the model's own (custom) collection, even though
/// the shared `BuildsQueries` trait spells the parameter as the base
/// `Support\Collection`. A callback typed with the collection it really
/// receives is fine; one typed with something unrelated is not. A
/// parameter declared as the base collection still accepts one, since that
/// is a demand on the caller rather than something Eloquent builds.
#[cfg(feature = "laravel")]
#[test]
fn eloquent_chunk_callback_receives_the_models_collection() {
    let php = r#"<?php
namespace Illuminate\Support {
    /** @template TKey of array-key @template TValue */
    class Collection {}
}
namespace Illuminate\Database\Concerns {
    /** @template TValue */
    trait BuildsQueries {
        /**
         * @param  int  $count
         * @param  callable(\Illuminate\Support\Collection<int, TValue>, int): mixed  $callback
         * @return bool
         */
        public function chunk($count, callable $callback) { return true; }
    }
}
namespace Illuminate\Database\Eloquent {
    abstract class Model {
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public static function query() {}
    }
    /** @template TModel of \Illuminate\Database\Eloquent\Model */
    class Builder {
        /** @use \Illuminate\Database\Concerns\BuildsQueries<TModel> */
        use \Illuminate\Database\Concerns\BuildsQueries;
        /** @return \Illuminate\Database\Eloquent\Collection<int, TModel> */
        public function get() {}
    }
    /**
     * @template TKey of array-key
     * @template TModel
     * @extends \Illuminate\Support\Collection<TKey, TModel>
     */
    class Collection extends \Illuminate\Support\Collection {}
    /** @template TCollection */
    trait HasCollection {}
}
namespace App {
    use Illuminate\Database\Eloquent\Collection;
    use Illuminate\Database\Eloquent\HasCollection;
    use Illuminate\Database\Eloquent\Model;

    class Order extends Model {}

    /**
     * @template TKey of array-key
     * @template TModel
     * @extends Collection<TKey, TModel>
     */
    class ProductCollection extends Collection {}

    class Product extends Model {
        /** @use HasCollection<ProductCollection> */
        use HasCollection;
    }

    function takesProducts(ProductCollection $p): void {}

    class Keeper {
        /** @param Collection<int, Product> $products */
        public function keep(Collection $products): void {}
    }

    /** @param Collection<int, Product> $plain */
    function f(Collection $plain): void {
        (new Keeper())->keep($plain);
        Order::query()->chunk(100, function (Collection $orders): void {});
        Product::query()->chunk(100, function (ProductCollection $products): void {});
        Product::query()->chunk(100, function (\Illuminate\Support\Collection $products): void {});
        Order::query()->chunk(100, function (ProductCollection $wrong): void {});
        Product::query()->chunk(100, function (Collection $products): void {
            if (!$products instanceof ProductCollection) {
                $products = new ProductCollection();
            }
            takesProducts($products);
        });
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("ProductCollection"), "{messages:?}");
}

/// IDE helpers write `@method static Builder|User query()` into the model's
/// docblock. The bare `Builder` in that tag must not replace the builder of
/// the model `query()` returns, or `each()` hands its callback the base
/// `Model` and a callback typed with the model is reported (#623).
#[cfg(feature = "laravel")]
#[test]
fn eloquent_query_method_tag_keeps_the_model_in_each_callback() {
    let php = r#"<?php
namespace Illuminate\Database\Concerns {
    /** @template TValue */
    trait BuildsQueries {
        /**
         * @param  callable(TValue, int): mixed  $callback
         * @param  int  $count
         * @return bool
         */
        public function each(callable $callback, $count = 1000) { return true; }
    }
}
namespace Illuminate\Database\Eloquent {
    abstract class Model {
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public static function query() {}
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public function newQuery() {}
    }
    /** @template TModel of \Illuminate\Database\Eloquent\Model */
    class Builder {
        /** @use \Illuminate\Database\Concerns\BuildsQueries<TModel> */
        use \Illuminate\Database\Concerns\BuildsQueries;
    }
}
namespace App {
    use Illuminate\Database\Eloquent\Model;

    class Post extends Model {}

    /**
     * @method static \Illuminate\Database\Eloquent\Builder|User newQuery()
     * @method static \Illuminate\Database\Eloquent\Builder|User query()
     */
    class User extends Model {}

    function f(): void {
        User::query()->each(fn (User $user) => $user);
        User::query()->each(fn (Post $post) => $post);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(
        messages[0].contains("accepts App\\Post, but is passed App\\User"),
        "{messages:?}"
    );
}

/// A parameter merely *declared* as the base `Collection<int, Product>`
/// might be a plain collection the caller built itself, so it does not
/// get the custom-collection treatment the way a `get()`/`chunk()` value
/// Eloquent actually produced does (see
/// `eloquent_chunk_callback_receives_the_models_collection` above). Once
/// an `instanceof ProductCollection` check proves it really is the custom
/// collection, though, narrowing must update the tracked type string
/// along with the class, or a later argument check still compares
/// against the pre-narrowing `Collection<int, Product>` and reports a
/// spurious mismatch.
#[test]
fn instanceof_on_a_declared_base_collection_narrows_to_the_custom_collection() {
    let php = r#"<?php
namespace Illuminate\Database\Eloquent {
    /** @template TKey of array-key @template TModel */
    class Collection {}
    /** @template TCollection */
    trait HasCollection {}
}
namespace App {
    use Illuminate\Database\Eloquent\Collection;
    use Illuminate\Database\Eloquent\HasCollection;

    class Product {
        /** @use HasCollection<ProductCollection> */
        use HasCollection;
    }

    /**
     * @template TKey of array-key
     * @template TModel
     * @extends Collection<TKey, TModel>
     */
    class ProductCollection extends Collection {}

    function takesProducts(ProductCollection $p): void {}

    /** @param Collection<int, Product> $c */
    function f(Collection $c): void {
        if ($c instanceof ProductCollection) {
            takesProducts($c);
        }
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// `Event::class` inside `Acme\Model\Events` names the `Event` declared in
/// that namespace, even when a global class of the same short name is
/// loaded (the `event` extension's `Event`, say).
#[test]
fn class_constant_names_the_same_namespace_class_over_a_global_one() {
    let backend = create_test_backend();
    backend.update_ast("file:///global.php", "<?php\nfinal class Event {}\n");
    backend.update_ast(
        "file:///Model.php",
        "<?php\nnamespace Acme\\Model;\nabstract class Model {}\n",
    );
    backend.update_ast(
        "file:///Event.php",
        "<?php\nnamespace Acme\\Model\\Events;\nuse Acme\\Model\\Model;\nclass Event extends Model {}\n",
    );
    let php = r#"<?php
namespace Acme\Model\Events;

use Acme\Model\Model;

final class EventSubcategory extends Model
{
    /** @param class-string<Model> $related */
    public function belongsTo(string $related): void {}

    public function takesModel(Model $model): void {}

    public function event(): void
    {
        $this->belongsTo(Event::class);
        $class = Event::class;
        $this->belongsTo($class);
        $this->takesModel(new $class());
    }
}
"#;
    let messages = messages_with_code(
        &collect_diagnostics_with(&backend, php, Backend::collect_argument_type_diagnostics),
        "type_mismatch_argument",
    );
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A branch that `!== null` makes impossible, after an `instanceof` chain
/// has ruled out every class the value could be, holds `never` there, so
/// nothing used inside it is checked against the `null` already excluded.
#[test]
fn no_argument_error_in_branch_a_null_check_makes_impossible() {
    let php = r#"<?php
class A {}
class B {}
class Item {
    /** @var A|B|null */
    public $key;
}
function describe(object $o): string { return ''; }
function f(Item $item, ?A $p): void {
    if ($item->key instanceof A) {
        return;
    } elseif ($item->key instanceof B) {
        return;
    } elseif ($item->key !== null) {
        describe($item->key);
    }
    if ($p instanceof A) {
        return;
    } elseif ($p !== null) {
        describe($p);
    }
}
"#;
    let messages = messages_with_code(&collect_slow(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// A loop over an array known to be empty never binds its value variable,
/// so the body must not see what a same-named variable held before it.
#[test]
fn a_loop_over_an_empty_array_does_not_bind_the_outer_value() {
    let php = r#"<?php
final class GeneratedConfig { public const EXTENSIONS = []; }
function maybe(): ?string { return null; }
function probe(array $lookup): bool {
    $package = maybe();
    foreach (array_keys(GeneratedConfig::EXTENSIONS) as $package) {
        if (array_key_exists($package, $lookup)) {
            return true;
        }
    }
    return false;
}
"#;
    let slow = collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        php,
        Backend::collect_slow_diagnostics,
    );
    assert!(!has_type_error(&slow), "slow: {slow:#?}");
    let diags = collect_with_full_stubs(php);
    assert!(!has_type_error(&diags), "{diags:#?}");
}

/// An override's narrower native return type wins over an interface method
/// declared `: ?self` that reaches the class through an ancestor: binding
/// that `self` to the interface must not make the inherited `?Node` look
/// like a docblock type richer than the override's own `?Owner`.
#[test]
fn override_return_type_beats_an_inherited_interface_self() {
    let php = r#"<?php
interface Node { public function getParent(): ?self; }
interface Artifact extends Node {}
abstract class AbstractArtifact implements Artifact {
    public function getParent(): ?Node { return null; }
}
abstract class AbstractCallable extends AbstractArtifact {}
class Owner extends AbstractArtifact {}
class Method extends AbstractCallable {
    public function getParent(): ?Owner { return null; }
}
function takes_owner(Owner $o): void {}
function probe(Method $m): void {
    $parent = $m->getParent();
    if ($parent) {
        takes_owner($parent);
    }
}
"#;
    let diags = collect_slow(php);
    assert!(!has_type_error(&diags), "{diags:#?}");
}

// ─── Type-check functions narrow property accesses (#466) ──────────────────

#[test]
fn is_resource_narrows_nullable_resource_property() {
    let php = r#"<?php
declare(strict_types=1);
namespace Repro;
final class IsResource
{
    /** @var resource|null */
    private $stream = null;
    public function close(): void
    {
        if (\is_resource($this->stream)) {
            \fclose($this->stream);
        }
    }
    public function closeUnqualified(): void
    {
        if (is_resource($this->stream)) {
            fclose($this->stream);
        }
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "is_resource() should narrow $this->stream to resource: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn is_resource_narrows_nullable_resource_local_variable() {
    let php = r#"<?php
declare(strict_types=1);
namespace Repro;
/** @param resource|null $stream */
function close($stream): void
{
    if (\is_resource($stream)) {
        \fclose($stream);
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "is_resource() should narrow $stream to resource: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn negated_is_resource_early_return_narrows_property() {
    let php = r#"<?php
declare(strict_types=1);
namespace Repro;
final class IsResource
{
    /** @var resource|null */
    private $stream = null;
    public function close(): void
    {
        if (!\is_resource($this->stream)) {
            return;
        }
        \fclose($this->stream);
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "!is_resource() guard clause should narrow $this->stream after it: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn nullable_resource_property_outside_guard_still_flagged() {
    let php = r#"<?php
declare(strict_types=1);
namespace Repro;
final class IsResource
{
    /** @var resource|null */
    private $stream = null;
    public function close(): void
    {
        if (\is_resource($this->stream)) {
            echo 'open';
        }
        \fclose($this->stream);
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "passing the unguarded nullable property should still be flagged: {messages:?}"
    );
    assert!(
        messages[0].contains("null does not satisfy resource"),
        "unexpected message: {messages:?}"
    );
}

#[test]
fn fully_qualified_type_guard_narrows_property() {
    // `\is_string($this->name)` names the same guard as `is_string(...)`;
    // the leading backslash must not hide the property from narrowing.
    let php = r#"<?php
declare(strict_types=1);
namespace Repro;
final class Named
{
    /** @var string|null */
    private $name = null;
    /** @var iterable<int>|null */
    private $items = null;
    public function run(): void
    {
        if (\is_string($this->name)) {
            \strlen($this->name);
        }
        if (\is_iterable($this->items)) {
            $this->walk($this->items);
        }
    }
    /** @param iterable<int> $items */
    private function walk(iterable $items): void {}
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "a fully-qualified type guard should narrow the property: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn property_exists_narrows_property_path() {
    let php = r#"<?php
declare(strict_types=1);
namespace Repro;
class Foo {}
final class Holder
{
    private Foo $obj;
    public function __construct() { $this->obj = new Foo(); }
    public function read(): void
    {
        if (\property_exists($this->obj, 'bar')) {
            echo $this->obj->bar;
        }
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("'bar' not found")),
        "property_exists() should prove $this->obj->bar exists: {diags:?}"
    );
}

#[test]
fn a_member_check_on_mixed_keeps_it_passable_as_an_object() {
    let php = r#"<?php
function report(?object $node): void {}

/** @param mixed $node */
function visit($node): void {
    if (property_exists($node, 'tagName')) {
        report($node);
    }
    if (method_exists($node, 'getName')) {
        report($node);
    }
    report($node);
}
function exits(mixed $node): void {
    if (!property_exists($node, 'tagName')) {
        return;
    }
    report($node);
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "checking a mixed value should not make it an error to pass: {:?}",
        messages_with_code(&diags, "type_mismatch_argument")
    );
}

#[test]
fn a_member_check_still_rejects_what_it_rules_out() {
    let php = r#"<?php
function report(?object $node): void {}
function number(int $n): void {}

function wrong(mixed $node): void {
    if (property_exists($node, 'tagName')) {
        number($node);
    }
}
/** @param object|string $node */
function declared($node): void {
    if (property_exists($node, 'tagName')) {
        report($node);
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        2,
        "neither an object nor a string is an int, and a declared object|string is not an object: {messages:?}"
    );
}

#[test]
fn a_class_named_like_a_template_does_not_shadow_the_template() {
    let php = r#"<?php
namespace {
    trait T {}
}

namespace App {
    interface Node { public function getId(): string; }

    /** @template T of Node */
    final class Items {
        /** @param T[] $items */
        public function __construct(array $items) {
            foreach ($items as $item) {
                $item->getId();
            }
        }
    }

    final class D {
        public function run(string $dir): void {
            new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($dir));
        }
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        diags.is_empty(),
        "a template should win over the global trait `T`: {diags:?}"
    );
}

#[test]
fn a_stub_constructor_template_still_checks_its_bound() {
    let php = r#"<?php
function f(\ArrayIterator $it): void {
    new \RecursiveIteratorIterator($it);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "an ArrayIterator is neither a RecursiveIterator nor an IteratorAggregate: {diags:?}"
    );
}

/// A generic iterator parameter still names a class: being `Traversable`
/// is not enough to pass for a `RecursiveIterator<…>`.
#[test]
fn a_generic_iterator_parameter_checks_the_class_it_names() {
    let wrong = r#"<?php
/** @param RecursiveIterator<int, string> $it */
function g($it): void {}
g(new ArrayIterator([]));
"#;
    let diags = collect_with_full_stubs(wrong);
    assert!(
        has_type_error(&diags),
        "an ArrayIterator is no RecursiveIterator: {diags:?}"
    );
    let right = r#"<?php
/** @param RecursiveIterator<int, string> $it */
function g($it): void {}
g(new RecursiveArrayIterator([]));
"#;
    let diags = collect_with_full_stubs(right);
    assert!(diags.is_empty(), "{diags:?}");
}

/// A `RecursiveIteratorIterator` yields the leaves of the iterator it
/// wraps, not that iterator.
#[test]
fn recursive_iterator_iterator_yields_the_wrapped_elements() {
    let php = r#"<?php
/** @param array<string, int> $data */
function size(array $data): int {
    $total = 0;
    $leaves = new RecursiveIteratorIterator(new RecursiveArrayIterator($data));
    foreach ($leaves as $datum) {
        $total += strlen((string) $datum);
    }
    return $total;
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(diags.is_empty(), "{diags:?}");
}

const BARE_GENERIC_DEFAULT_PRELUDE: &str = r#"<?php
final class Resp {}
final class Prom {}

/** @template TAsync of bool = false */
final class P {
    /** @return (TAsync is false ? Resp : Prom) */
    public function get(): Resp|Prom { return new Resp(); }
}

/**
 * @template TAsync of bool
 * @param P<TAsync> $p
 * @return P<TAsync>
 */
function configure(P $p): P { return $p; }

function takesResp(Resp $r): void {}
"#;

#[test]
fn a_bare_generic_argument_binds_a_method_template_to_its_default() {
    let php = format!(
        "{BARE_GENERIC_DEFAULT_PRELUDE}
function run(P $p): void {{
    takesResp($p->get());
    takesResp(configure($p)->get());
}}
"
    );
    let diags = collect(&php);
    assert!(
        !has_type_error(&diags),
        "a bare `P` is `P<false>`, so `get()` returns `Resp`: {diags:?}"
    );
}

#[test]
fn a_conditional_on_a_template_bound_to_bool_takes_both_branches() {
    let php = format!(
        "{BARE_GENERIC_DEFAULT_PRELUDE}
/** @param P<bool> $p */
function run(P $p): void {{
    takesResp($p->get());
}}
"
    );
    let diags = collect(&php);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("got Resp|Prom")
                || message_text(&d.message).contains("got Prom|Resp")),
        "`bool is false` may go either way: {diags:?}"
    );
}

#[test]
fn a_chained_callback_sees_the_decided_conditional_type_arguments() {
    let php = r#"<?php
final class Item { public int $id = 1; }

/**
 * @template TKey of array-key
 * @template TValue
 */
class Coll
{
    /**
     * @template TGroupKey of array-key
     *
     * @param  (callable(TValue, TKey): TGroupKey)|array|string  $groupBy
     * @param  bool  $preserveKeys
     * @return static<
     *  ($groupBy is (array|string) ? array-key : TGroupKey),
     *  static<($preserveKeys is true ? TKey : int), ($groupBy is array ? mixed : TValue)>
     * >
     */
    public function groupBy($groupBy, $preserveKeys = false) {}

    /**
     * @template TMapValue
     * @param  callable(TValue, TKey): TMapValue  $callback
     * @return static<TKey, TMapValue>
     */
    public function map(callable $callback) {}
}

function takesInt(int $i): void {}

/** @param Coll<int, Item> $items */
function test(Coll $items): void
{
    $items->groupBy('id')->map(fn ($group) => takesInt($group));
    $g = $items->groupBy('id');
    $g->map(fn ($group) => takesInt($group));
}
"#;
    let diags = collect_slow(php);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(messages.len(), 2, "got: {messages:?}");
    assert!(
        messages.iter().all(|m| m.contains("got Coll<int, Item>")),
        "each group is a `Coll<int, Item>`, got: {messages:?}"
    );
}

#[test]
fn a_literal_constructor_argument_binds_a_literal_bounded_class_template() {
    let php = r#"<?php
final class ArrNode { public function children(): void {} }
final class StrNode {}

/** @template T of 'array'|'string' = 'array' */
final class TB {
    /** @param T $type */
    public function __construct(string $name, string $type = 'array') {}

    /** @return (T is 'array' ? ArrNode : StrNode) */
    public function root(): object { return new ArrNode(); }
}

function takesInt(int $i): void {}

function test(string $s): void
{
    $t = new TB('x', 'array');
    $t->root()->children();
    takesInt((new TB('x', 'string'))->root());
    takesInt((new TB('x', $s))->root());
}
"#;
    let diags = collect_slow(php);
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("'children'")),
        "`'array'` binds `T` to the literal, so `root()` is an `ArrNode`: {diags:?}"
    );
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        messages.iter().any(|m| m.contains("got StrNode")),
        "`'string'` takes the else branch: {messages:?}"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("got ArrNode|StrNode") || m.contains("got StrNode|ArrNode")),
        "a plain `string` may be either: {messages:?}"
    );
}

#[test]
fn an_annotated_closure_binds_a_chained_template_from_its_body() {
    let php = r#"<?php
final class Item {}
final class Banner {
    /** @var Coll<int, Item> */
    public Coll $items;
}

/**
 * @template TKey of array-key
 * @template TValue
 */
class Coll
{
    /**
     * @template TFlatMapKey of array-key
     * @template TFlatMapValue
     * @param  callable(TValue, TKey): (Coll<TFlatMapKey, TFlatMapValue>|array<TFlatMapKey, TFlatMapValue>)  $callback
     * @return static<TFlatMapKey, TFlatMapValue>
     */
    public function flatMap(callable $callback) {}

    /**
     * @param  (callable(TValue, TKey): bool)|null  $callback
     * @return static
     */
    public function filter(?callable $callback = null) {}
}

/** @param Coll<int, Banner> $banners */
function test(Coll $banners): void
{
    $banners->flatMap(fn (Banner $b): Coll => $b->items)
        ->filter(fn (Item $i): bool => true);
    $banners->flatMap(fn (Banner $b): Coll => $b->items)
        ->filter(fn (Banner $i): bool => true);
}
"#;
    let diags = collect_slow(php);
    let messages = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "only the `Banner` callback is wrong: {messages:?}"
    );
    assert!(
        messages[0].contains("callable(Item, int): bool"),
        "the closure returns `Coll<int, Item>`, not a bare `Coll`: {messages:?}"
    );
}

// ─── Array arguments bind templates through their shape ─────────────────────

/// The type `takesInt()` reports for each `takesInt(…)` line of `body`, in
/// order, with `id()`, `pairs()` and `first()` declared as generic helpers.
fn shape_binding_messages(body: &str) -> Vec<String> {
    let php = format!(
        r#"<?php
function takesInt(int $i): void {{}}
/**
 * @template T
 * @param T $a
 * @return T
 */
function id(mixed $a): mixed {{ return $a; }}
/**
 * @template K of array-key
 * @template V
 * @param array<K, V> $a
 * @return list<V>
 */
function pairs(array $a): array {{ return []; }}
/**
 * @template T
 * @param array{{k: T}} $a
 * @return T
 */
function first(array $a): mixed {{ return $a['k']; }}
final class R {{
    /** @return list<\stdClass> */
    public function all(): array {{ return []; }}
    public function c(): void {{
        $t = ['k' => 'str'];
        {body}
    }}
}}
"#
    );
    messages_with_code(
        &collect_slow_with_full_stubs(&php),
        "type_mismatch_argument",
    )
}

#[test]
fn an_array_literal_inside_a_nested_call_keeps_its_shape() {
    let msgs = shape_binding_messages("takesInt(array_values(id(['k' => 'str'])));");
    assert_eq!(msgs, ["Argument 1 ($i) expects int, got array{'str'}"]);
}

#[test]
fn a_key_value_template_binds_from_a_shape() {
    let msgs = shape_binding_messages("takesInt(pairs($t));\n        takesInt(array_values($t));");
    assert_eq!(
        msgs,
        [
            "Argument 1 ($i) expects int, got list<'str'>",
            "Argument 1 ($i) expects int, got array{'str'}",
        ]
    );
}

#[test]
fn a_template_inside_a_shape_param_binds_from_the_matching_entry() {
    let msgs =
        shape_binding_messages("takesInt(first($t));\n        takesInt(first(['k' => 'str']));");
    assert_eq!(
        msgs,
        [
            "Argument 1 ($i) expects int, got 'str'",
            "Argument 1 ($i) expects int, got 'str'",
        ]
    );
}

/// A comment inside an array argument says nothing about its entries, so
/// a template binds as it does without the comment.
#[test]
fn a_comment_in_an_array_argument_changes_nothing() {
    let messages = |shape: &str, map: &str, list: &str| {
        let php = format!(
            r#"<?php
function takesInt(int $i): void {{}}
/**
 * @template T
 * @param array{{k: T}} $a
 * @return T
 */
function entry(array $a): mixed {{ return $a['k']; }}
/**
 * @template K of array-key
 * @param array<K, mixed> $a
 * @return K
 */
function key_in(array $a): mixed {{ return key($a); }}
/**
 * @template T
 * @param array<T> $a
 * @return T
 */
function value_in(array $a): mixed {{ return current($a); }}
final class R {{
    public function c(): void {{
        takesInt(entry({shape}));
        takesInt(key_in({map}));
        takesInt(value_in({list}));
    }}
}}
"#
        );
        messages_with_code(&collect(&php), "type_mismatch_argument")
    };
    let plain = messages("['k' => 'str']", "['a' => 1]", "['x']");
    assert_eq!(
        plain,
        [
            "Argument 1 ($i) expects int, got 'str'",
            "Argument 1 ($i) expects int, got string",
            "Argument 1 ($i) expects int, got 'x'",
        ]
    );
    assert_eq!(
        messages(
            "['k' /* key */ => /* value */ 'str' /* end */]",
            "[# first\n'a' /* key */ => 1]",
            "['x', // last\n]",
        ),
        plain
    );
}

/// An array callable and an entry read straight out of an array literal are
/// the same with a comment inside, and a member read from that entry has the
/// member's type rather than the entry's.
#[test]
fn an_array_literal_inside_an_argument_is_read_without_its_comments() {
    let messages = messages_with_code(
        &collect(
            r#"<?php
/**
 * @template T
 * @param T $a
 * @return T
 */
function same(mixed $a): mixed { return $a; }
function takesInt(int $i): void {}
final class Foo {
    public string $p = 'x';
    public function name(): string { return 'x'; }
}
final class R {
    public function c(Foo $foo): void {
        takesInt(same(array_map([$foo, 'name'], [1])));
        takesInt(same(array_map([$foo, /* m */ 'name', /* n */], [1])));
        takesInt(same([1, $foo][1]->name()));
        takesInt(same([1, /* a */ $foo][1]->name()));
        takesInt(same([$foo, 1][0]->p));
        takesInt(same([$foo /* a */, 1][0]->p));
    }
}
"#,
        ),
        "type_mismatch_argument",
    );
    assert_eq!(
        messages,
        [
            "Argument 1 ($i) expects int, got list{string}",
            "Argument 1 ($i) expects int, got list{string}",
            "Argument 1 ($i) expects int, got string",
            "Argument 1 ($i) expects int, got string",
            "Argument 1 ($i) expects int, got string",
            "Argument 1 ($i) expects int, got string",
        ]
    );
}

#[test]
fn array_map_reads_the_element_type_of_a_call_on_a_parenthesised_new() {
    let msgs = shape_binding_messages(
        "array_map(fn(\\stdClass $s) => $s->name, (new R())->all());\n        takesInt(pairs((new R())->all()));",
    );
    assert_eq!(msgs, ["Argument 1 ($i) expects int, got list<stdClass>"]);
}

const TEMPLATE_NAMED_LIKE_A_CLASS: &str = r#"<?php
namespace {
    trait T {}
}

namespace App {
    class Art {}

    class Filter {
        public function accept(Art $artifact): bool { return true; }
    }

    /** @template T of Art */
    class ArtList {
        /** @param T[] $artifacts */
        public function __construct(array $artifacts) {
            foreach ($artifacts as $artifact) {
                (new Filter())->accept($artifact);
            }
        }
    }

    interface Node {
        /**
         * @template T of Node
         * @param class-string<T> $targetType
         * @return T|null
         */
        public function first($targetType);

        /** @return Node[] */
        public function children(): array;
    }

    abstract class AbstractNode implements Node {
        public function first($targetType): ?Node {
            foreach ($this->children() as $node) {
                if ($node instanceof $targetType) {
                    return $node;
                }
                if (($child = $node->first($targetType)) !== null) {
                    return $child;
                }
            }
            return null;
        }
    }
}
"#;

#[test]
fn a_template_shadows_a_class_of_the_same_name_in_argument_checks() {
    let diags = collect(TEMPLATE_NAMED_LIKE_A_CLASS);
    assert!(
        !has_type_error(&diags),
        "`T` is the template, not the global trait, got: {diags:?}"
    );
}

#[test]
fn a_template_shadows_a_class_of_the_same_name_in_return_checks() {
    let diags = collect_diagnostics_with(
        &create_test_backend(),
        TEMPLATE_NAMED_LIKE_A_CLASS,
        Backend::collect_return_type_diagnostics,
    );
    assert!(
        messages_with_code(&diags, "type_mismatch_return").is_empty(),
        "`T` is the template, not the global trait, got: {diags:?}"
    );
}

/// `new ReflectionClass($this)` inside a namespaced class binds the stub's
/// template to that class, not to a global class of the same short name.
#[test]
fn reflection_class_of_this_binds_template_to_namespaced_class() {
    let php = r#"<?php
namespace {
    class Request {}
}

namespace App\Requests {

use ReflectionClass;
use ReflectionProperty;

abstract class Request {
    /** @return array<string, mixed> */
    public function toArray(): array {
        $reflection = new ReflectionClass($this);
        $out = [];
        foreach ($reflection->getProperties(ReflectionProperty::IS_PRIVATE) as $var) {
            $out[$var->getName()] = $var->getValue($this);
        }
        return $out;
    }
}
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
}

/// A `@return` naming an imported subclass that shares its short name with
/// the native return type refines that type rather than repeating it.
#[test]
fn docblock_subclass_sharing_native_short_name_refines_return() {
    let php = r#"<?php
namespace Adapter {
    use ReflectionProperty as CoreReflectionProperty;

    final class ReflectionProperty extends CoreReflectionProperty {}

    final class ReflectionClass {
        /** @return ReflectionProperty */
        public function getProperty(string $name): \ReflectionProperty {}
    }
}

namespace Consumer {
    use Adapter\ReflectionClass;
    use Adapter\ReflectionProperty;

    function take(ReflectionProperty $p): void {}

    function run(ReflectionClass $c): void {
        take($c->getProperty('x'));
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(!has_type_error(&diags), "unexpected diagnostics: {diags:?}");
}

/// A docblock class that is not the native class or a subclass of it does
/// not replace the native type: PHP enforces the hint, so a method's return
/// value and the argument it takes are what the hint says.
#[test]
fn docblock_class_unrelated_to_native_type_loses_to_it() {
    let lib = r#"<?php
namespace Lib;

class Base {}
class Other {}

class Factory {
    /** @return Other */
    public function make(): Base { return new Base(); }

    /** @param Other $b */
    public function take(Base $b): void {}
}
"#;
    let php = r#"<?php
namespace App;

use Lib\Base;
use Lib\Factory;
use Lib\Other;

function takeBase(Base $b): void {}
function takeOther(Other $o): void {}

function run(Factory $f): void {
    takeBase($f->make());
    $f->take(new Base());
    takeOther($f->make());
}
"#;
    let backend = create_test_backend();
    backend.update_ast("file:///lib.php", lib);
    backend.update_ast("file:///test.php", php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    let msgs = messages_with_code(&out, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "only `takeOther($f->make())` passes a `Base` where an `Other` is expected, got: {msgs:?}"
    );
    assert!(msgs[0].contains("Other"), "got: {msgs:?}");
}

/// The same for a property, a promoted constructor property, and a
/// function's return type and parameter.
#[test]
fn docblock_class_unrelated_to_native_property_or_function_type_loses_to_it() {
    let php = r#"<?php
namespace App;

class Base {}
class Other {}

class Holder {
    /** @var Other */
    public Base $item;

    public function __construct(
        /** @var Other */
        public Base $promoted,
    ) {}
}

/** @return Other */
function make(): Base { return new Base(); }

/** @param Other $b */
function handle(Base $b): void {}

function takeBase(Base $b): void {}

function run(Holder $h): void {
    takeBase($h->item);
    takeBase($h->promoted);
    takeBase(make());
    handle(new Base());
    new Holder(new Base());
}
"#;
    let diags = collect(php);
    assert!(!has_type_error(&diags), "unexpected diagnostics: {diags:?}");
}

/// A docblock class that does narrow the native type still refines it: a
/// subclass of a native class, and a class implementing a native interface.
#[test]
fn docblock_class_narrowing_native_type_still_refines_it() {
    let lib = r#"<?php
namespace Lib;

interface Shape {}
class Base {}
final class Sub extends Base {}
final class Circle implements Shape {}

class Factory {
    /** @return Sub */
    public function make(): Base { return new Sub(); }

    /** @return Circle|null */
    public function shape(): ?Shape { return new Circle(); }

    /** @var Sub */
    public Base $item;
}

/** @return Sub */
function make(): Base { return new Sub(); }
"#;
    let php = r#"<?php
namespace App;

use Lib\Circle;
use Lib\Factory;
use Lib\Sub;

function takeSub(Sub $s): void {}
function takeCircle(?Circle $c): void {}

function run(Factory $f): void {
    takeSub($f->make());
    takeCircle($f->shape());
    takeSub($f->item);
    takeSub(\Lib\make());
}
"#;
    let backend = create_test_backend();
    backend.update_ast("file:///lib.php", lib);
    backend.update_ast("file:///test.php", php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    let msgs = messages_with_code(&out, "type_mismatch_argument");
    assert!(msgs.is_empty(), "unexpected diagnostics: {msgs:?}");
}

/// `self::NUM` in a class that shares its short name with a global class
/// reads the constant off the enclosing class, not off the global one.
#[test]
fn self_constant_argument_binds_template_in_class_named_like_global() {
    let php = r#"<?php
declare(strict_types=1);

namespace {
    class Clash {}
}

namespace App {
    /**
     * @template T
     * @param T $x
     * @return T
     */
    function id(mixed $x): mixed { return $x; }

    function takesString(string $s): void {}

    class Clash
    {
        const NUM = 5;

        public function f(): void
        {
            takesString(id(self::NUM));
        }
    }
}
"#;
    let diags = collect(php);
    assert!(
        diags
            .iter()
            .any(|d| message_text(&d.message).contains("got 5")),
        "`id(self::NUM)` must bind `T` to the constant's value, got: {diags:?}",
    );
    assert!(
        !diags
            .iter()
            .any(|d| message_text(&d.message).contains("Clash")),
        "`self` is `App\\Clash`, not the class itself as a value, got: {diags:?}",
    );
}

// ─── Literal key writes into a literal key domain ──────────────────────────

#[test]
fn a_write_under_a_literal_key_keeps_a_literal_key_domain() {
    let php = r#"<?php
enum Country: string { case DK = 'dk'; case EN = 'en'; }

/** @param array<value-of<Country>, string> $texts */
function save(array $texts): void {}

/** @param array<value-of<Country>, string> $texts */
function f(array $texts): void {
    $texts[Country::EN->value] = 'x';
    save($texts);
}

/** @param array<'a'|'b', string> $texts */
function strings(array $texts): void {}

/** @param array<'a'|'b', string> $t */
function g(array $t): void {
    $t['a'] = 'x';
    strings($t);
}

/** @param array<1|2, string> $texts */
function ints(array $texts): void {}

/** @param array<1|2, string> $t */
function h(array $t): void {
    $t[2] = 'x';
    ints($t);
}
"#;
    let diags = collect(php);
    assert!(
        !has_type_error(&diags),
        "A write under a key the domain already has should keep the domain, got: {diags:?}"
    );
}

#[test]
fn a_write_under_a_new_literal_key_adds_just_that_key() {
    let php = r#"<?php
/** @param array<'a'|'b', string> $texts */
function strings(array $texts): void {}

/** @param array<'a'|'b'|'c', string> $texts */
function wider(array $texts): void {}

/** @param array<'a'|'b', string> $t */
function g(array $t): void {
    $t['c'] = 'x';
    wider($t);
    strings($t);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "Only the call that does not allow 'c' should be flagged, got: {msgs:?}"
    );
    assert!(
        msgs[0].contains("array{c: 'x', ...<'a'|'b', string>}"),
        "The written key should sit beside the literal domain, got: {msgs:?}"
    );
}

/// A `(string)` cast keeps what is known about its operand: a number casts
/// to a `numeric-string`, and an object to whatever its `__toString()`
/// declares, inherited or not. A cast of a plain `string` stays one.
#[test]
fn string_cast_keeps_what_the_operand_spells() {
    let php = r#"<?php
declare(strict_types=1);

namespace App;

/** @param non-empty-string $s */ function nes(string $s): void {}
/** @param numeric-string $s */   function num(string $s): void {}

class Name {
    /** @return non-empty-string */
    public function __toString(): string { return 'x'; }
}

final class FullName extends Name {}

final class Plain {
    public function __toString(): string { return ''; }
}

function f(int $i, float $x, Name $n, FullName $full, ?int $maybe, Plain $plain, string $text): void {
    num((string) $i);
    num((string) $x);
    nes((string) $n);
    nes((string) $full);
    $cast = (string) $i;
    num($cast);
    nes((string) $maybe);
    nes((string) $plain);
    num((string) $text);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 3, "got {messages:?}");
    assert!(
        messages[0].contains("''|(lowercase-string&numeric-string&uppercase-string)"),
        "{messages:?}"
    );
    assert!(messages[1].ends_with("got string"), "{messages:?}");
    assert!(messages[2].ends_with("got string"), "{messages:?}");
}

/// An `int<a, b>` operand keeps its bounds through `+`, and a loop counter
/// computed from the value a `strpos()` found covers every pass, so neither
/// widens to `int` in front of an `int<0, max>` parameter. Subtracting does
/// move the bound below zero, which is still reported.
#[test]
fn int_range_survives_arithmetic_and_loops() {
    let php = r#"<?php
/** @param int<0, max> $n */
function nonNeg(int $n): void {}

function f(string $u): void {
    $p = strpos($u, 'x');
    if ($p !== false) {
        nonNeg($p);
        nonNeg($p + 1);
        nonNeg($p - 1);
    }
    $offset = 0;
    while (($pos = strpos($u, 'x', $offset)) !== false) {
        nonNeg($offset);
        $offset = $pos + 1;
    }
    $count = 0;
    foreach (str_split($u) as $_) {
        nonNeg($count);
        $count = $count + 1;
    }
    nonNeg($count);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].ends_with("got int<-1, max>"), "{messages:?}");
}

// ─── Operators overloaded by GMP and BcMath\Number ──────────────────────────

/// `GMP` and `BcMath\Number` overload the arithmetic operators, so an
/// operation on one of them produces another, whichever side it is on and
/// whatever the other operand is.
#[test]
fn overloaded_number_arithmetic_produces_the_class() {
    let php = r#"<?php
declare(strict_types=1);

use BcMath\Number;

function takesNumber(Number $v): void {}
function takesGmp(\GMP $v): void {}

function f(Number $price, int $qty, string $rate): void {
    takesNumber($price * $qty);
    takesNumber($qty - $price);
    takesNumber($price / $rate);
    takesNumber($price % 3);
    takesNumber($price ** 2);
    takesNumber(-$price);
    $price += 1;
    takesNumber($price);
}

function g(\GMP $l, \GMP $r, ?\GMP $maybe): void {
    takesGmp($l + $r);
    takesGmp(2 * $l);
    takesGmp($l % $r);
    takesGmp($l | $r);
    takesGmp($l << 2);
    takesGmp(~$l);
    takesGmp(-$l);
    takesGmp($maybe + 1);
    $l &= $r;
    takesGmp($l);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "Operators on GMP and BcMath\\Number should produce the class, got: {diags:?}"
    );
}

/// The overloaded result is the class itself, not something that also
/// satisfies a number parameter.
#[test]
fn overloaded_number_arithmetic_is_not_an_int() {
    let php = r#"<?php
declare(strict_types=1);

function takes_int(int $x): void {}

function g(\GMP $l): void {
    takes_int($l + 1);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "GMP + int passed to an int parameter should be flagged, got: {diags:?}"
    );
}

/// `BcMath\Number` does not overload the bitwise operators: `&` on one
/// keeps the ordinary `int` result rather than becoming a `Number`.
#[test]
fn bcmath_number_bitwise_is_not_overloaded() {
    let php = r#"<?php
declare(strict_types=1);

use BcMath\Number;

function takesNumber(Number $v): void {}

function f(Number $n): void {
    takesNumber($n & 1);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(
        has_type_error(&diags),
        "Number & int should not be typed as a Number, got: {diags:?}"
    );
}

/// A scope called on a query is grafted onto the builder, but `self` and
/// `static` in its signature still name the model that declares it, not
/// the builder the call goes through.
#[cfg(feature = "laravel")]
#[test]
fn scope_self_param_names_the_model_when_called_on_a_query() {
    let php = r#"<?php
namespace Illuminate\Database\Eloquent\Attributes {
    #[\Attribute]
    class Scope {}
}
namespace Illuminate\Database\Eloquent {
    abstract class Model {
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public static function query() {}
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public function newQuery() {}
    }
    /** @template TModel of \Illuminate\Database\Eloquent\Model */
    class Builder {}
}
namespace App\Models {
    use Illuminate\Database\Eloquent\Attributes\Scope;
    use Illuminate\Database\Eloquent\Builder;
    use Illuminate\Database\Eloquent\Model;

    class Post extends Model {
        #[Scope]
        protected function relatedTo(Builder $query, self $post): void {}
        #[Scope]
        protected function maybeRelatedTo(Builder $query, ?self $post): void {}
        #[Scope]
        protected function explicitlyRelatedTo(Builder $query, Post $post): void {}
        public function scopeLegacyRelatedTo(Builder $query, self $post): void {}
    }
    class Comment extends Model {}

    function usage(Post $post, Comment $comment): void {
        Post::query()->relatedTo($post);
        Post::query()->maybeRelatedTo($post);
        Post::query()->maybeRelatedTo(null);
        Post::query()->explicitlyRelatedTo($post);
        Post::query()->legacyRelatedTo($post);
        $post->newQuery()->relatedTo($post);
        Post::relatedTo($post);
        Post::query()->relatedTo($comment);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(messages.len(), 1, "got {messages:?}");
    assert!(messages[0].contains("Comment"), "{messages:?}");
}

#[test]
fn caller_import_still_names_its_own_annotated_types() {
    let backend = create_test_backend();
    backend.update_ast("file:///global.php", "<?php\nclass Event {}\n");
    backend.update_ast(
        "file:///models.php",
        "<?php\nnamespace App\\Models;\n\nclass Event {}\nfunction takes(Event $e): void {}\n",
    );
    let php = r#"<?php
namespace App\Service;

use App\Models\Event;
use function App\Models\takes;

class S {
    /** @var Event */
    private $e;
    /** @return Event */
    public function get() { return $this->e; }
    /** @param Event $p */
    public function run($p): void {
        /** @var Event $v */
        $v = make();
        takes($v);
        takes($p);
        takes($this->e);
        takes($this->get());
        $c = fn(): Event => new Event();
        takes($c());
    }
}
"#;
    backend.update_ast("file:///test.php", php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    let msgs = messages_with_code(&out, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "`Event` written in this file means the imported `App\\Models\\Event`, \
         not the global `Event`: {msgs:?}"
    );
}

#[test]
fn this_bound_to_a_template_names_the_class_not_a_same_named_global_one() {
    let backend = create_test_backend();
    backend.update_ast("file:///global.php", "<?php\nclass Request {}\n");
    backend.update_ast(
        "file:///box.php",
        r#"<?php
/** @template T of object */
class Box {
    /** @param T|class-string<T> $objectOrClass */
    public function __construct(object|string $objectOrClass) {}
}
"#,
    );
    let php = r#"<?php
namespace Acme\Requests;

abstract class Request
{
    public function wrap(): \Box
    {
        return new \Box($this);
    }
}
"#;
    backend.update_ast("file:///test.php", php);
    let mut out = Vec::new();
    backend.collect_argument_type_diagnostics("file:///test.php", php, &mut out);
    let msgs = messages_with_code(&out, "type_mismatch_argument");
    assert!(
        msgs.is_empty(),
        "`$this` binds `T` to `Acme\\Requests\\Request`, not the global `Request`: {msgs:?}"
    );
}

#[test]
fn equality_assertion_narrows_to_the_literal_value() {
    // The same thing `$width === 4` proves: the value itself, not just
    // its scalar category.
    let php = format!(
        r#"<?php
{ASSERT_SAME}
final class WidthTest extends TestCase {{
    public function testWidth(int|string $width): void {{
        $this->assertSame(4, $width);
        $this->label($width);
    }}
    private function label(\stdClass $s): void {{}}
}}
"#
    );
    let diags = collect_with_full_stubs(&php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().any(|m| m.ends_with("got 4")),
        "`assertSame(4, $width)` proves `$width` is 4, got: {msgs:?}"
    );
}

#[test]
fn array_udiff_family_accepts_trailing_callback() {
    let php = r#"<?php
function test(array $a, array $b, array $c): void {
    array_udiff($a, $b, fn($x, $y) => $x <=> $y);
    array_udiff($a, $b, $c, fn($x, $y) => $x <=> $y);
    array_diff_ukey($a, $b, fn($x, $y) => $x <=> $y);
    array_uintersect_uassoc($a, $b, fn($x, $y) => $x <=> $y, fn($x, $y) => $x <=> $y);
}
"#;
    let diags = collect_with_full_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(msgs.is_empty(), "unexpected type errors: {msgs:?}");
}

#[test]
fn array_udiff_still_checks_its_first_argument() {
    let php = r#"<?php
function test(array $b): void {
    array_udiff('nope', $b, fn($x, $y) => $x <=> $y);
}
"#;
    let diags = collect_with_full_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "expected the string argument to be reported: {msgs:?}"
    );
}

#[test]
fn array_udiff_checks_its_trailing_arguments() {
    let php = r#"<?php
function test(array $a): void {
    array_udiff($a, 42, fn($x, $y) => $x <=> $y);
}
"#;
    let diags = collect_with_full_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "expected the int argument to be reported: {msgs:?}"
    );
}

#[test]
fn arguments_to_a_variadic_are_checked_against_its_element_type() {
    let php = r#"<?php
class Item {}
function tags(int $count, string ...$tags): void {}
tags(1, 'a', 'b', new Item());
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(msgs.len(), 1, "expected one mismatch: {msgs:?}");
    assert!(
        msgs[0].starts_with("Argument 4 ($tags) expects string, got Item"),
        "{msgs:?}"
    );
}

#[test]
fn named_argument_collected_by_a_variadic_is_checked() {
    let php = r#"<?php
class Item {}
function tags(string ...$tags): void {}
tags(first: 'a', second: new Item());
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(msgs.len(), 1, "expected one mismatch: {msgs:?}");
}

#[test]
fn variadic_typed_by_docblock_is_checked_against_the_tag() {
    let php = r#"<?php
class Item {}
/** @param Item ...$items */
function items(...$items): void {}
items(new Item(), new Item());
items(new Item(), 'nope');
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(msgs.len(), 1, "expected one mismatch: {msgs:?}");
}

/// Magento's `__(...$argc)` tags its variadic `@param array $argc`: the
/// array the arguments are collected into, with no element type, so
/// any argument is accepted, as PHPStan reads it.
#[test]
fn variadic_tagged_as_a_bare_array_accepts_any_argument() {
    let php = r#"<?php
/** @param array $argc */
function __(...$argc): string { return ''; }
/** @param list $parts */
function join_parts(...$parts): string { return ''; }
__('The cart could not be saved.', 3);
join_parts('a', 1);
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(msgs.is_empty(), "expected no mismatch: {msgs:?}");
}

#[test]
fn mockery_constructor_arguments_are_not_checked_against_the_mocked_class() {
    // Strict, or the int would coerce to the string a class name is.
    let php = r#"<?php
declare(strict_types=1);

namespace Mockery {
interface LegacyMockInterface {}
interface MockInterface extends LegacyMockInterface {}
}

namespace {
use Mockery\LegacyMockInterface;
use Mockery\MockInterface;

class Connector { public function __construct(string $key) {} }

class Mockery
{
    /**
     * @template TMock of object
     *
     * @param array<class-string<TMock>|TMock|Closure(LegacyMockInterface&MockInterface&TMock):LegacyMockInterface&MockInterface&TMock|array<TMock>> $args
     *
     * @return LegacyMockInterface&MockInterface&TMock
     */
    public static function mock(...$args) {}
}

/**
 * @template TSpy of object
 *
 * @param array<class-string<TSpy>|TSpy|Closure(LegacyMockInterface&MockInterface&TSpy):LegacyMockInterface&MockInterface&TSpy|array<TSpy>> $args
 *
 * @return LegacyMockInterface&MockInterface&TSpy
 */
function spy(...$args) {}

function takes(Connector $c): void {}

function test(): void
{
    takes(Mockery::mock(Connector::class, ['api_key']));
    takes(spy(Connector::class, ['api_key']));
    Mockery::mock(Connector::class, 42);
}
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "only the int argument should be reported: {msgs:?}"
    );
    assert!(msgs[0].starts_with("Argument 2 ($args)"), "{msgs:?}");
}

#[test]
fn template_named_twice_in_one_parameter_is_checked_against_its_bound() {
    let php = r#"<?php
/** @template T of object */
class Mirror {
    /** @param T|class-string<T> $objectOrClass */
    public function __construct(object|string $objectOrClass) {}
}
class Item {}
function test(string $name): void {
    new Mirror(Item::class);
    new Mirror(new Item());
    new Mirror($name);
}
"#;
    let diags = collect(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert_eq!(
        msgs.len(),
        1,
        "only the plain string should be reported: {msgs:?}"
    );
    assert!(msgs[0].ends_with("got string"), "{msgs:?}");
}

#[test]
fn conditional_equality_assertion_binds_its_template_from_the_arguments() {
    let php = r#"<?php
/**
 * @template T
 * @param T $expected
 * @phpstan-assert-if-true =T $actual
 */
function same(mixed $expected, mixed $actual): bool { return $expected === $actual; }

final class Width {
    public function run(int|string|null $width): void {
        if (same(4, $width)) {
            $this->label($width);
        }
    }
    private function label(\stdClass $s): void {}
}
"#;
    let diags = collect_with_full_stubs(php);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().any(|m| m.ends_with("got 4")),
        "inside `if (same(4, $width))`, `$width` is 4, got: {msgs:?}"
    );
}

// ─── A positive assertion of a nullable or union type ──────────────────────

/// The classes and assertion helpers the union-assertion tests share. Each
/// test reads the narrowed type off the "got …" of a `\stdClass` parameter.
const UNION_ASSERTIONS: &str = r#"
class Pet {}
final class Dog extends Pet {}
final class Cat {}

/** @phpstan-assert ?Dog $x */
function isMaybeDog(mixed $x): void {}

/** @phpstan-assert Dog|int $x */
function isDogOrInt(mixed $x): void {}

/** @phpstan-assert-if-true ?Dog $x */
function maybeDog(mixed $x): bool { return true; }

/**
 * @template ExpectedType
 * @param ExpectedType $expected
 * @phpstan-assert =ExpectedType $actual
 */
function assertSame(mixed $expected, mixed $actual): void {}

/**
 * @template ExpectedType of object
 * @param class-string<ExpectedType> $expected
 * @phpstan-assert ExpectedType $actual
 */
function assertInstanceOf(string $expected, mixed $actual): void {}

function label(\stdClass $s): void {}
"#;

fn union_assertion_got(body: &str) -> Vec<String> {
    let php = format!("<?php\n{UNION_ASSERTIONS}\n{body}\n");
    let diags = collect_with_full_stubs(&php);
    messages_with_code(&diags, "type_mismatch_argument")
        .into_iter()
        .filter_map(|m| m.rsplit_once("got ").map(|(_, got)| got.to_string()))
        .collect()
}

#[test]
fn a_nullable_class_assertion_keeps_the_null() {
    let got = union_assertion_got(
        r#"function f(Dog|Cat|null $x): void {
    isMaybeDog($x);
    label($x);
}"#,
    );
    assert_eq!(got, ["Dog|null"]);
}

#[test]
fn a_class_and_scalar_union_assertion_keeps_both_halves() {
    let got = union_assertion_got(
        r#"function f(Dog|Cat|int|string $x): void {
    isDogOrInt($x);
    label($x);
}"#,
    );
    assert_eq!(got, ["Dog|int"]);
}

#[test]
fn a_conditional_nullable_class_assertion_keeps_the_null() {
    let got = union_assertion_got(
        r#"function f(Dog|Cat|null $x): void {
    if (maybeDog($x)) {
        label($x);
    }
}"#,
    );
    assert_eq!(got, ["Dog|null"]);
}

#[test]
fn an_equality_assertion_bound_to_a_nullable_class_keeps_the_null() {
    let got = union_assertion_got(
        r#"function f(?Dog $expected, Dog|Cat|null $actual): void {
    assertSame($expected, $actual);
    label($actual);
}"#,
    );
    assert_eq!(got, ["Dog|null"]);
}

#[test]
fn an_equality_assertion_bound_to_a_scalar_union_narrows_to_it() {
    let got = union_assertion_got(
        r#"function f(int|string $expected, int|string|float|null $actual): void {
    assertSame($expected, $actual);
    label($actual);
}"#,
    );
    assert_eq!(got, ["int|string"]);
}

#[test]
fn an_instance_assertion_from_a_class_string_variable_keeps_its_subclasses() {
    let got = union_assertion_got(
        r#"/** @param class-string<Pet> $petClass */
function f(string $petClass, Dog|Pet|int $x): void {
    assertInstanceOf($petClass, $x);
    label($x);
}"#,
    );
    assert_eq!(got, ["Dog|Pet"]);
}

/// `assertSame($row['k'] ?? null, $dog)` on a `mixed` entry binds the
/// template to `mixed|null`, which any value satisfies, so the subject keeps
/// its type rather than picking up the `null`.
#[test]
fn an_equality_assertion_bound_to_mixed_or_null_keeps_the_subject() {
    let got = union_assertion_got(
        r#"/** @param array<string, mixed> $data */
function f(array $data, Dog $actual): void {
    assertSame($data['k'] ?? null, $actual);
    label($actual);
}"#,
    );
    assert_eq!(got, ["Dog"]);
}

// ─── Mismatches against docblock types (docblock-type-mismatches) ───────────

/// Every kind of type mismatch in `php`, with `docblock-type-mismatches`
/// as given; `None` leaves it unset.
fn docblock_type_mismatches(php: &str, docblock_types: Option<bool>) -> Vec<Diagnostic> {
    let backend = create_test_backend();
    let uri = "file:///docblock_types.php";
    let mut cfg = backend.config();
    cfg.diagnostics.docblock_type_mismatches = docblock_types;
    backend.set_config(cfg);
    backend.update_ast(uri, php);
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut diags);
    backend.collect_return_type_diagnostics(uri, php, &mut diags);
    backend.collect_property_type_diagnostics(uri, php, &mut diags);
    diags
}

/// Each mismatch here breaks only a docblock type: the native type, where
/// there is one, accepts the value.
const DOCBLOCK_ONLY: &str = r#"<?php
declare(strict_types=1);

class Response {}

/** @param Response $r */
function takes_response($r): void {}

/** @param Response $r */
function takes_response_or_string(Response|string $r): void {}

/** @return string */
function untyped_return() {
    return new Response();
}

/** @return Response */
function narrowed_return(): Response|string {
    return 'plain text';
}

class Holder {
    /** @var Response */
    public $untyped;

    /** @var Response */
    public Response|string $narrowed;

    public function run(): void {
        takes_response('x');
        takes_response_or_string('x');
        $this->untyped = 'x';
        $this->narrowed = 'x';
    }
}
"#;

#[test]
fn docblock_types_are_checked_by_default() {
    let diags = docblock_type_mismatches(DOCBLOCK_ONLY, None);
    assert_eq!(diags.len(), 6, "got {diags:?}");
}

#[test]
fn switching_docblock_types_off_checks_only_native_types() {
    let diags = docblock_type_mismatches(DOCBLOCK_ONLY, Some(false));
    assert!(diags.is_empty(), "got {diags:?}");
}

#[test]
fn native_mismatches_are_reported_with_docblock_types_off() {
    let php = r#"<?php
declare(strict_types=1);

class Response {}

/** @param Response $r */
function takes_response(Response $r): void {}

/** @return Response */
function wrong_return(): Response {
    return 'many';
}

class Holder {
    /** @var Response */
    public Response $prop;

    public function run(): void {
        takes_response('x');
        $this->prop = 'x';
    }
}
"#;
    let diags = docblock_type_mismatches(php, Some(false));
    let codes: Vec<_> = diags
        .iter()
        .map(|d| match &d.code {
            Some(Code::String(code)) => code.as_str(),
            other => panic!("unexpected code {other:?}"),
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            "type_mismatch_argument",
            "type_mismatch_return",
            "type_mismatch_property",
        ],
        "got {diags:?}"
    );
}

/// A method's own parameters and return go through the class's
/// `MethodInfo` rather than the function index.
#[test]
fn methods_are_checked_against_native_types_with_docblock_types_off() {
    let php = r#"<?php
declare(strict_types=1);

class Response {}

class Controller {
    /** @param Response $module */
    public function __construct($id, $module) {}

    /** @return string */
    public function actionIndex() {
        return new Response();
    }

    /** @return Response */
    public function actionSave(): Response|string {
        return 'plain text';
    }

    /** @return Response */
    public function actionBroken(): Response {
        return 'plain text';
    }
}

new Controller('test', []);
"#;
    assert_eq!(docblock_type_mismatches(php, None).len(), 4);
    let diags = docblock_type_mismatches(php, Some(false));
    assert_eq!(diags.len(), 1, "got {diags:?}");
    assert_eq!(
        diags[0].code,
        Some(Code::String("type_mismatch_return".into())),
        "got {diags:?}"
    );
}

// ─── Unions some members of which fit (partial-union-mismatches) ────────────

/// Every kind of type mismatch in `php`, with `partial-union-mismatches`
/// as given; `None` leaves it unset.
fn partial_union_mismatches(php: &str, partial_union: Option<bool>) -> Vec<Diagnostic> {
    let backend = create_test_backend();
    let uri = "file:///partial_union.php";
    let mut cfg = backend.config();
    cfg.diagnostics.partial_union_mismatches = partial_union;
    backend.set_config(cfg);
    backend.update_ast(uri, php);
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(uri, php, &mut diags);
    backend.collect_return_type_diagnostics(uri, php, &mut diags);
    backend.collect_property_type_diagnostics(uri, php, &mut diags);
    diags
}

const PARTIAL_UNION: &str = r#"<?php
declare(strict_types=1);
function label(string $text): void {}

class Holder {
    public string $name = '';

    public function run(array|string $a, array|string $b, int|string $c, ?string $d): string {
        label($a);
        $this->name = $b;
        label($d);
        return $c;
    }
}
"#;

#[test]
fn a_union_some_members_of_which_fit_is_reported_by_default() {
    // `possibly-empty-mismatches` is on in the test environment, so the
    // `?string` argument is reported too.
    let diags = partial_union_mismatches(PARTIAL_UNION, None);
    assert_eq!(diags.len(), 4, "got {diags:?}");
}

#[test]
fn switching_partial_union_mismatches_off_leaves_them_out() {
    let diags = partial_union_mismatches(PARTIAL_UNION, Some(false));
    assert!(diags.is_empty(), "got {diags:?}");
}

/// No member fits, so there is no value for which the code works.
#[test]
fn a_union_no_member_of_which_fits_is_always_reported() {
    let php = r#"<?php
declare(strict_types=1);
function label(string $text): void {}

class Holder {
    public string $name = '';

    public function run(array|int $a, array|float $b, int|float $c): string {
        label($a);
        $this->name = $b;
        return $c;
    }
}
"#;
    assert_eq!(partial_union_mismatches(php, Some(false)).len(), 3);
}

/// A call that cannot see a method goes to `__call`, which takes any
/// arguments, while a call from inside the class is checked against the
/// method's own signature.  Both orders are checked so a target resolved
/// for one call site is never reused for the other.
#[test]
fn unreachable_method_with_magic_handler_is_not_type_checked() {
    let class = r#"
class Magic {
    public function __call(string $name, array $args): mixed { return null; }
    protected function hidden(int $value): void {}
    public function inside(): void { $this->hidden('x'); }
}
"#;
    let outside = "function test(Magic $magic): void { $magic->hidden('x'); }\n";
    for php in [
        format!("<?php\n{class}{outside}"),
        format!("<?php\n{outside}{class}"),
    ] {
        let diags = collect_slow(&php);
        let inside_line = php
            .lines()
            .position(|l| l.contains("function inside"))
            .unwrap() as u32;
        let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
        assert_eq!(lines, vec![inside_line], "got: {diags:?}");
    }
}

/// A value that passed `ctype_digit()` holds only digits, so casting it to
/// `int` cannot give a negative number, until the value is written again.
#[test]
fn int_cast_of_a_ctype_digit_checked_value_is_non_negative() {
    let php = r#"<?php
namespace App;

function guarded(string $delay): void {
    if (!ctype_digit($delay)) {
        return;
    }
    sleep((int) $delay);
}

function inBody(mixed $delay): void {
    if (\ctype_digit($delay) && $delay !== '') {
        sleep((int) $delay);
    }
}

function inElse(string $delay): void {
    if (!ctype_digit($delay)) {
        return;
    } else {
        sleep(intval($delay));
    }
}

function unchecked(string $delay): void {
    sleep((int) $delay);
}

function wrongBranch(string $delay): void {
    if (ctype_digit($delay)) {
        return;
    }
    sleep((int) $delay);
}

function rewritten(string $delay, string $other): void {
    if (ctype_digit($delay)) {
        $delay = $other;
        sleep((int) $delay);
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    let lines: Vec<u32> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(s)) if s == "type_mismatch_argument"))
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, vec![25, 32, 38], "got: {diags:?}");
}

/// Built-ins take the integers and open streams PHP accepts, and still
/// reject what it does not.
#[test]
fn builtin_parameters_accept_what_php_accepts() {
    let php = r#"<?php
namespace App;

/** @param resource $stream */
function streams($stream, \GdImage $image): void {
    exif_read_data($stream);
    bzopen($stream, 'r');
    imagepng($image, $stream);
    imagegif($image, $stream);
    imagejpeg($image, $stream);
    imagewbmp($image, $stream);
    imageavif($image, $stream);
    imagepng($image, null);
    bzread($stream, 100);
}

function numbers(string $data, int $offset): void {
    strpos($data, 'a', $offset);
    mb_strpos($data, 'a', -3);
    time_nanosleep(0, 500);
    time_nanosleep(1, 0);
    gmp_pow(2, 0);
}

function rejected(\GdImage $image): void {
    strpos('a', 'a', 'x');
    time_nanosleep(-1, 0);
    gmp_pow(2, -1);
    exif_read_data([]);
    imageavif($image, []);
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    let lines: Vec<u32> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(s)) if s == "type_mismatch_argument"))
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, vec![25, 26, 27, 28, 29], "got: {diags:?}");
}

/// Converting an expression that is already an integer keeps its range,
/// whether the operand is a call, a property or an arithmetic expression.
#[test]
fn int_cast_of_a_non_variable_operand_keeps_its_range() {
    let php = r#"<?php
namespace App;

class Job {
    /** @var int<0, max> */
    public int $delay = 0;
    public int $offset = 0;

    /** @return int<0, max> */
    public function wait(): int { return 0; }
    public function skew(): int { return 0; }
}

function kept(int $seconds, Job $job): void {
    sleep((int) max(0, $seconds));
    sleep(intval(max(0, $seconds)));
    sleep((int) (max(0, $seconds)));
    sleep((int) $job->wait());
    sleep((int) $job->delay);
    sleep((int) ($job->wait() + 1));
    $delay = (int) max(0, $seconds);
    sleep($delay);
}

function unbounded(int $seconds, Job $job): void {
    sleep((int) min(0, $seconds));
    sleep((int) $job->skew());
    sleep((int) $job->offset);
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    let lines: Vec<u32> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(s)) if s == "type_mismatch_argument"))
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, vec![25, 26, 27], "got: {diags:?}");
}

/// The non-negative cast survives being assigned to a variable first.
#[test]
fn int_cast_of_a_ctype_digit_checked_value_assigned_to_a_variable_is_non_negative() {
    let php = r#"<?php
namespace App;

function inBody(string $delay): void {
    if (ctype_digit($delay)) {
        $seconds = (int) $delay;
        sleep($seconds);
    }
}

function guarded(string $delay): void {
    if (!ctype_digit($delay)) {
        return;
    }
    $seconds = (int) $delay;
    sleep($seconds);
}

function unchecked(string $delay): void {
    $seconds = (int) $delay;
    sleep($seconds);
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    let lines: Vec<u32> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(s)) if s == "type_mismatch_argument"))
        .map(|d| d.range.start.line)
        .collect();
    assert_eq!(lines, vec![20], "got: {diags:?}");
}

/// A constant named in a class constant's initializer is never looked up
/// through the reading file's namespace.
#[test]
fn constant_initializer_does_not_read_constants_through_the_readers_namespace() {
    use crate::common::create_psr4_workspace;

    let caller = r#"<?php
namespace App;

const LIMIT = 'text';

function takes(array $a): void {}

function test(): void {
    takes(\Lib\Box::MAX);
}
"#;
    let files = vec![
        (
            "src/Lib/Box.php",
            "<?php\nnamespace Lib;\n\nconst LIMIT = 5;\n\nclass Box\n{\n    const MAX = LIMIT;\n}\n",
        ),
        ("src/App/run.php", caller),
    ];
    let composer = r#"{"autoload":{"psr-4":{"Lib\\":"src/Lib/","App\\":"src/App/"}}}"#;
    let (backend, dir) = create_psr4_workspace(composer, &files);
    let uri = crate::common::file_uri(&dir.path().join("src/App/run.php"));
    backend.update_ast(&uri, caller);
    let mut diags = Vec::new();
    backend.collect_argument_type_diagnostics(&uri, caller, &mut diags);
    let msgs = messages_with_code(&diags, "type_mismatch_argument");
    assert!(
        msgs.iter().all(|m| !m.contains("'text'")),
        "`Lib\\Box`'s initializers are not read in `App`'s namespace, got: {msgs:?}"
    );
}

/// `global $a` rebinds `$a` to the global of that name, so the value the
/// local held before is gone even when nothing is known about the global.
#[test]
fn global_statement_replaces_what_the_local_held() {
    let php = r#"<?php
function takesInt(int $i): void {}

function test(): void {
    $a = 'text';
    global $a;
    takesInt($a);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert!(messages.is_empty(), "got {messages:?}");
}

/// An `array_reduce()` callback named by an array callable binds the
/// carry to the method's return, and a `!empty()` check rules out the
/// empty array that would reduce to `null`.
#[test]
fn array_reduce_with_array_callable_returns_the_method_type() {
    let php = r#"<?php
class C {
    /**
     * @param array{children?: list<array<mixed>>} $a
     * @return array
     */
    public static function reduceOrder($array, $a) {
        $array = $array ?: [];
        if (!empty($a['children'])) {
            $array = array_merge($array, array_reduce($a['children'], [static::class, 'reduceOrder']));
        }
        return $array;
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// An untyped subject that passes `!empty()` is truthy, and handed to a
/// parameter declared `array` a truthy value can only be a non-empty
/// array, so `array_reduce()` cannot return the `null` it gives back for
/// an empty one.
#[test]
fn array_reduce_of_untyped_truthy_value_is_not_nullable() {
    let php = r#"<?php
class C {
    /** @return array */
    public static function reduceOrder($array, $a) {
        $array = $array ?: [];
        if (!empty($a['children'])) {
            $array = array_merge($array, array_reduce($a['children'], [static::class, 'reduceOrder']));
        }
        return $array;
    }

    /** @return array */
    public static function declared(mixed $c) {
        if ($c) {
            return array_reduce($c, [static::class, 'reduceOrder']);
        }
        return [];
    }

    /** @return array */
    public static function plain($c) {
        if ($c) {
            return array_reduce($c, [static::class, 'reduceOrder']);
        }
        return [];
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "got: {:?}",
        diags
            .iter()
            .map(|d| (d.range.start.line, &d.message))
            .collect::<Vec<_>>()
    );
}

/// A truthy `mixed` joined with other values on another branch is still
/// `mixed` short of some falsy values, so it is not checked against a
/// parameter's type any more than `mixed` is.
#[test]
fn truthy_mixed_joined_with_other_values_is_not_checked() {
    let php = r#"<?php
/** @return array<string>|string */
function build() { return ''; }
function take(string $s): void {}
function test(array $error): void {
    if (empty($error['message'])) {
        $message = build();
    } else {
        $message = $error['message'];
    }
    take($message);
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "got: {:?}",
        diags
            .iter()
            .map(|d| (d.range.start.line, &d.message))
            .collect::<Vec<_>>()
    );
}

/// Indexing a union of arrays reads what every alternative holds, so an
/// `array<TValue>` template bound from the element is the join of both
/// shapes and neither alternative fails the parameter it was inferred from.
#[test]
fn union_of_shapes_binds_template_from_every_alternative() {
    let php = r#"<?php
class C {
    public static function reduceOrder($array, $a) { return []; }

    /** @param list<string> $list */
    public static function t(array $regions, array $list, $w) {
        $tree = ['' => ['name' => '', 'children' => []]];
        $trees = array_fill_keys(array_keys($regions), $tree);
        foreach ($list as $name) {
            $r = (string) $w;
            $trees[$r]['']['children'][$name] = ['name' => $name, 'weight' => $w];
        }
        foreach ($regions as $region_name => $region) {
            $x = array_reduce($trees[$region_name], [static::class, 'reduceOrder']);
        }
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert!(
        !has_type_error(&diags),
        "union of shapes should bind TValue from both alternatives, got: {:?}",
        diags.iter().map(|d| &d.message).collect::<Vec<_>>()
    );
}

/// A call statement remembers its argument-less call arguments under their
/// written form, and a later read of the same call text answers from that
/// entry. The entry has to be what the call resolves to, its conditional
/// return included, not the wider declared type.
#[test]
fn a_repeated_call_with_a_conditional_return_keeps_its_branch() {
    let php = r#"<?php
class Generated {}
class Maker {
    /** @return ($flag is true ? Generated : string) */
    public function make($flag = false): string|Generated {}
}
function take(string $s): void {}
function run(Maker $m): void {
    take($m->make());
    take($m->make());
}
"#;
    let messages: Vec<String> = collect(php)
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(messages.is_empty(), "{messages:?}");
}

/// A check on such a call narrows the branch its conditional return picks,
/// so a guard against `null` leaves the plain `string` the call returns
/// without arguments.
#[test]
fn a_checked_call_with_a_conditional_return_narrows_its_branch() {
    let php = r#"<?php
class Generated {}
class Maker {
    /** @return ($flag is true ? Generated : string|null) */
    public function make($flag = false): string|Generated|null {}
}
function take(string $s): void {}
function run(Maker $m): void {
    if ($m->make() !== null) {
        take($m->make());
    }
}
"#;
    let messages: Vec<String> = collect(php)
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert!(messages.is_empty(), "{messages:?}");
}

/// The argument-type messages for `php`, in order.
fn argument_messages(php: &str) -> Vec<String> {
    collect(php)
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

/// A client whose `send()` answers by its class template, which defaults to
/// a synchronous client.
const ASYNC_CLIENT: &str = r#"<?php
class Response {
    public function body(): string { return ''; }
}
class Promise {}
/** @template TAsync of bool = false */
class Client {
    /** @return (TAsync is false ? Response : Promise) */
    public function send(): Response|Promise {}
}
function takeResponse(Response $r): void {}
function takePromise(Promise $p): void {}
"#;

#[test]
fn a_repeated_call_decided_by_a_class_template_default_keeps_its_branch() {
    let php = format!(
        "{ASYNC_CLIENT}function run(Client $c): void {{\n    takeResponse($c->send());\n    takeResponse($c->send());\n}}\n"
    );
    let messages = argument_messages(&php);
    assert!(messages.is_empty(), "{messages:?}");

    let php = format!(
        "{ASYNC_CLIENT}function run(Client $c): void {{\n    takePromise($c->send());\n    takePromise($c->send());\n}}\n"
    );
    assert_eq!(argument_messages(&php).len(), 2);
}

#[test]
fn a_repeated_call_decided_by_the_receivers_template_argument_keeps_its_branch() {
    for (client, take) in [
        ("Client<false>", "takeResponse"),
        ("Client<true>", "takePromise"),
    ] {
        let php = format!(
            "{ASYNC_CLIENT}/** @param {client} $c */\nfunction run(Client $c): void {{\n    {take}($c->send());\n    {take}($c->send());\n}}\n"
        );
        let messages = argument_messages(&php);
        assert!(messages.is_empty(), "{client}: {messages:?}");
    }
}

#[test]
fn a_repeated_inherited_call_with_a_conditional_return_keeps_its_branch() {
    let php = r#"<?php
class Generated {}
class Maker {
    /** @return ($flag is true ? Generated : string) */
    public function make($flag = false): string|Generated {}
}
class ChildMaker extends Maker {}
function take(string $s): void {}
function run(ChildMaker $m): void {
    take($m->make());
    take($m->make());
}
"#;
    let messages = argument_messages(php);
    assert!(messages.is_empty(), "{messages:?}");
}

/// A `$this`-keyed conditional is decided by the receiver, and left as
/// both branches when the receiver could still be either.
#[test]
fn a_repeated_call_decided_by_its_receiver_keeps_its_branch() {
    let fixture = r#"<?php
class Shape {
    /** @return ($this is Circle ? string : int) */
    public function label(): string|int {}
}
final class Circle extends Shape {}
function take(string $s): void {}
function takeInt(int $i): void {}
"#;
    let php = format!(
        "{fixture}function run(Circle $c): void {{\n    take($c->label());\n    take($c->label());\n}}\n"
    );
    let messages = argument_messages(&php);
    assert!(messages.is_empty(), "{messages:?}");

    let php = format!(
        "{fixture}function run(Shape $s): void {{\n    takeInt($s->label());\n    takeInt($s->label());\n}}\n"
    );
    let messages = argument_messages(&php);
    assert_eq!(messages.len(), 2, "{messages:?}");
}

/// `@param class-string<T>` with `@return T` reads as a conditional on the
/// class-string; without the argument, the call is still the declared type,
/// the second time too.
#[tokio::test]
async fn a_repeated_call_to_a_class_string_factory_keeps_the_declared_type() {
    let (text, cursor) = crate::common::split_cursor(
        r#"<?php
class Item {
    public function price(): int { return 0; }
}
class Factory {
    /**
     * @template T of Item
     * @param class-string<T> $class
     * @return T
     */
    public function make(string $class = Item::class): Item {}
}
function take(Item $item): void {}
function run(Factory $f): void {
    take($f->make());
    $f->make()->§
}
"#,
    );
    let backend = create_test_backend();
    let uri = Uri::from_file_path(std::env::temp_dir().join("repeated_factory.php")).unwrap();
    let labels =
        crate::common::complete_labels_at(&backend, &uri, &text, cursor.line, cursor.character)
            .await;
    assert!(labels.iter().any(|l| l.starts_with("price")), "{labels:?}");
}

/// A check that records an argument-less call without the call expression
/// at hand (here through a boolean the condition stored) still gives the
/// call its declared type, which the check then narrows.
#[test]
fn a_call_recorded_by_a_stored_condition_keeps_its_declared_type() {
    let php = r#"<?php
class Foo {}
class M {
    /** @return ($strict is true ? Foo : Foo|int) */
    public function get(bool $strict = false): Foo|int {}
}
function takeFoo(Foo $f): void {}
function run(M $m): void {
    $ok = !is_int($m->get());
    if ($ok) {
        takeFoo($m->get());
    }
}
"#;
    let messages = argument_messages(php);
    assert!(messages.is_empty(), "{messages:?}");
}

/// The branch a repeated call got is the receiver's: once the variable holds
/// a client with the other template argument, the call answers the other
/// branch.
#[test]
fn a_repeated_call_follows_a_reassigned_receiver() {
    let php = format!(
        "{ASYNC_CLIENT}/**\n * @param Client<false> $a\n * @param Client<true> $b\n */\nfunction run(Client $a, Client $b): void {{\n    $c = $a;\n    takeResponse($c->send());\n    $c = $b;\n    takePromise($c->send());\n}}\n"
    );
    let messages = argument_messages(&php);
    assert!(messages.is_empty(), "{messages:?}");
}

/// A `?->` check on the call adds a `null` that belongs to that spelling.
/// The plain call after it only runs once the receiver is set, so it reads
/// the branch alone.
#[test]
fn a_nullsafe_check_leaves_no_null_on_a_repeated_conditional_call() {
    let php = r#"<?php
class Generated {}
class Maker {
    /** @return ($flag is true ? Generated : string) */
    public function make($flag = false): string|Generated {}
}
function take(string $s): void {}
function run(?Maker $m): void {
    if ($m?->make() !== '') {}
    take($m->make());
}
"#;
    let messages = argument_messages(php);
    assert!(messages.is_empty(), "{messages:?}");
}

/// The argument-less call and the call with an argument are different
/// calls, each with its own branch, however they interleave.
#[test]
fn a_repeated_call_without_arguments_is_not_the_call_with_one() {
    let php = r#"<?php
class Generated {}
class Maker {
    /** @return ($flag is true ? Generated : string) */
    public function make($flag = false): string|Generated {}
}
function take(string $s): void {}
function takeGen(Generated $g): void {}
function run(Maker $m): void {
    take($m->make());
    takeGen($m->make(true));
    takeGen($m->make(true));
    take($m->make());
}
"#;
    let messages = argument_messages(php);
    assert!(messages.is_empty(), "{messages:?}");
}

/// A `foreach` over a list of names that writes each name's value under
/// that same name gives each key its own value, not every value at once.
#[test]
fn foreach_over_names_ties_each_value_to_its_key() {
    let php = r#"<?php
class Name {}
class Node {
    public int $flags = 0;
    public ?Name $extends = null;
    /** @var Name[] */
    public array $implements = [];
}
/** @param array{flags?: int, extends?: Name|null, implements?: Name[]} $subNodes */
function make(array $subNodes): void {}
function run(Node $node): void {
    $subNodes = [];
    foreach (['flags', 'extends', 'implements'] as $name) {
        $subNodes[$name] = $node->$name;
    }
    make($subNodes);
}
"#;
    let diags = collect_slow(php);
    assert!(!has_type_error(&diags), "{diags:?}");
}

/// The names are still all the loop variable may hold inside the body, so
/// a value that fits only one of them is reported.
#[test]
fn foreach_over_names_still_checks_the_body_against_every_name() {
    let php = r#"<?php
/** @param 'flags' $name */
function onlyFlags(string $name): void {}
function run(): void {
    foreach (['flags', 'extends'] as $name) {
        onlyFlags($name);
    }
}
"#;
    let diags = collect_slow(php);
    assert_eq!(type_error_count(&diags), 1, "{diags:?}");
}

/// A `foreach` binds its key on the first pass as on every later one, so a
/// check made on an offset read through the key's old value no longer
/// holds inside the loop.
#[test]
fn a_check_through_a_foreach_key_s_old_value_does_not_reach_the_loop() {
    let php = r#"<?php
function takes_int(int $i): void {}

/**
 * @param array<string, int|array<int>> $map
 * @param list<string> $keys
 */
function test(array $map, string $key, array $keys): void {
    if (is_int($map[$key])) {
        takes_int($map[$key]);
        foreach ($keys as $key) {
            takes_int($map[$key]);
        }
    }
}
"#;
    let diags = collect_slow_with_full_stubs(php);
    assert_eq!(
        type_error_count(&diags),
        1,
        "only the read through the rebound key may hold an array, got: {diags:?}"
    );
    assert!(
        diags
            .iter()
            .any(|d| d.range.start.line == 11 && message_text(&d.message).contains("array<int>")),
        "expected the loop's read to be reported, got: {diags:?}"
    );
}

/// A generic class whose templates only its constructor's array binds.
const BOX_CLASS: &str = r#"<?php
/**
 * @template Tk of array-key
 * @template Tv
 */
final class Box {
    /** @var array<Tk, Tv> */
    public array $items = [];
    /** @param iterable<Tk, Tv> $items */
    public function __construct(iterable $items) {}
    /**
     * @param Tk $k
     * @param Tv $v
     * @return Box<Tk, Tv>
     */
    public function add(int|string $k, mixed $v): Box { return $this; }
    /** @param Tv|null $v */
    public function maybe(mixed $v): void {}
    /** @param array<Tk, Tv> $v */
    public function addAll(array $v): void {}
    /** @param Box<Tk, Tv> $v */
    public function merge(Box $v): void {}
    /** @param callable(Tv): bool $v */
    public function filter(callable $v): void {}
}
"#;

#[test]
fn templates_bound_from_an_empty_array_accept_any_argument() {
    let php = format!(
        "{BOX_CLASS}{}",
        r#"
function test(bool $b): void {
    $box = new Box([]);
    $box->add('name', 'value');
    $box->add('name', 'value')->add('x', 5);
    (new Box([]))->add('a', 1)->add('b', 'c');
    $box->maybe('x');
    $box->addAll(['a' => 1]);
    $box->merge(new Box(['a' => 1]));
    $box->filter(fn(int $x): bool => $x > 1);
    if ($b) {
        $box = new Box([]);
    }
    $box->add('joined', 1);

    $empty = [];
    $fromVariable = new Box($empty);
    $fromVariable->add('name', 'value');
    $legacy = new Box(array());
    $legacy->add('name', 'value');
}
"#
    );
    let diags = collect_slow(&php);
    assert_eq!(
        type_error_count(&diags),
        0,
        "an empty array says nothing about what the box may hold later, got: {diags:?}"
    );
}

#[test]
fn templates_bound_from_an_empty_array_keep_the_native_hint() {
    let php = format!(
        "{BOX_CLASS}{}",
        r#"
function test(): void {
    $box = new Box([]);
    $box->add(new Box([]), 1);
}
"#
    );
    let diags = collect_slow(&php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        ["Argument 1 ($k) expects int|string, got Box<never, never>"],
    );
}

/// The inferred box comes first and last, so a cache that mixed up the two
/// specialisations would show either way.
#[test]
fn a_declared_never_argument_still_rejects_every_value() {
    let php = format!(
        "{BOX_CLASS}{}",
        r#"
/** @param Box<never, never> $declared */
function test(Box $declared): void {
    $inferred = new Box([]);
    $inferred->add('name', 'value');
    $declared->add('name', 'value');
    $declared->maybe('x');
    $inferred->maybe('x');
}
"#
    );
    let diags = collect_slow(&php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        [
            "Argument 1 ($k) expects never, got 'name'",
            "Argument 2 ($v) expects never, got 'value'",
            "Argument 1 ($v) expects null, got 'x'",
        ],
    );
}

/// `T of Animal` is some animal whatever the pen goes on to hold, and a bound
/// naming another template reads what that one accepts.
#[test]
fn templates_bound_from_an_empty_array_keep_their_bound() {
    let php = r#"<?php
namespace App;

class Animal {}
final class Cat extends Animal {}
final class Dog extends Animal {}

/** @template T of Animal */
class Pen {
    /** @param list<T> $animals */
    public function __construct(array $animals) {}
    /**
     * @param T $animal
     * @return static<T>
     */
    public function add($animal) { return $this; }
    /** @param T|null $animal */
    public function maybe($animal): void {}
    /** @param list<T> $animals */
    public function addAll(array $animals): void {}
}

/**
 * @template C of Cat
 * @extends Pen<C>
 */
final class CatPen extends Pen {}

/**
 * @template T of Animal
 * @template U of T
 */
final class Pair {
    /**
     * @param list<T> $first
     * @param list<U> $second
     */
    public function __construct(array $first, array $second) {}
    /** @param U $animal */
    public function second($animal): void {}
}

function test(): void {
    $pen = new Pen([]);
    $pen->add(new Cat())->add(new Dog());
    $pen->maybe(null);
    $pen->maybe(new Cat());
    $pen->addAll([new Cat(), new Dog()]);
    $pen->add('one');
    $pen->add(new Cat())->add('two');
    $pen->maybe('three');
    $pen->addAll(['four']);

    $cats = new CatPen([]);
    $cats->add(new Cat());
    $cats->add(new Dog());

    $pair = new Pair([], []);
    $pair->second(new Cat());
    $pair->second('five');
    $dogs = new Pair([new Dog()], []);
    $dogs->second(new Dog());
    $dogs->second(new Cat());
}
"#;
    let diags = collect_slow(php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        [
            "Argument 1 ($animal) expects App\\Animal, got 'one'",
            "Argument 1 ($animal) expects App\\Animal, got 'two'",
            "Argument 1 ($animal) expects App\\Animal|null, got 'three'",
            "Argument 1 ($animals) expects list<App\\Animal>, got array{'four'}",
            "Argument 1 ($animal) expects App\\Cat, got App\\Dog",
            "Argument 1 ($animal) expects App\\Animal, got 'five'",
            "Argument 1 ($animal) expects App\\Dog, got App\\Cat",
        ],
    );
}

#[test]
fn a_native_hint_narrower_than_the_bound_of_an_empty_array_template_is_kept() {
    let php = r#"<?php
class Animal {}
final class Cat extends Animal {}
final class Rock {}
/** @template T of object */
final class Pen {
    /** @param list<T> $animals */
    public function __construct(array $animals) {}
    /** @param T $animal */
    public function add(Animal $animal): void {}
    /** @param T|null $animal */
    public function maybe(?Animal $animal): void {}
}

function test(): void {
    $pen = new Pen([]);
    $pen->add(new Cat());
    $pen->maybe(null);
    $pen->add(new Rock());
    $pen->maybe(new Rock());
}
"#;
    let diags = collect_slow(php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        [
            "Argument 1 ($animal) expects Animal, got Rock",
            "Argument 1 ($animal) expects ?Animal, got Rock",
        ],
    );
}

/// The native hint is what PHP enforces, whatever a template in the docblock
/// is bound to.
#[test]
fn an_argument_has_to_fit_the_native_hint_beside_the_bound_template() {
    let php = r#"<?php
class Animal {}
final class Cat extends Animal {}
final class Dog extends Animal {}
final class Rock {}

/** @template T of object */
final class Pen {
    /** @param T $animal */
    public function add(Animal $animal): void {}
    /** @param T $animal */
    public function maybe(Animal $animal = null): void {}
    /** @param T ...$animals */
    public function addAll(Animal ...$animals): void {}
    /**
     * @template U of object
     * @param U $animal
     */
    public function swap(Animal $animal): void {}
}

/** @template T of Animal */
final class CatPen {
    /** @param list<T> $animals */
    public function __construct(array $animals) {}
    /** @param T $animal */
    public function add(Cat $animal): void {}
}

/**
 * @template T
 * @param T $animal
 */
function pet(Animal $animal): void {}

/**
 * @param Pen<object> $pen
 * @param Pen<mixed> $any
 * @param Pen<Cat> $cats
 */
function f(Pen $pen, Pen $any, Pen $cats): void {
    $pen->add(new Cat());
    $pen->maybe(null);
    $pen->addAll(new Cat(), new Dog());
    $pen->swap(new Cat());
    pet(new Cat());

    $pen->add(new Rock());
    $pen->maybe(new Rock());
    $pen->addAll(new Cat(), new Rock());
    $pen->swap(new Rock());
    $any->add(new Rock());
    $cats->add(new Dog());
    $cats->add(new Rock());
    pet(new Rock());

    $empty = new CatPen([]);
    $empty->add(new Cat());
    $empty->add(new Dog());
}
"#;
    let diags = collect_slow(php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        [
            "Argument 1 ($animal) expects Animal, got Rock",
            "Argument 1 ($animal) expects ?Animal, got Rock",
            "Argument 2 ($animals) expects Animal, got Rock",
            "Argument 1 ($animal) expects Animal, got Rock",
            "Argument 1 ($animal) expects Animal, got Rock",
            "Argument 1 ($animal) expects Cat, got Dog",
            "Argument 1 ($animal) expects Cat, got Rock",
            "Argument 1 ($animal) expects Animal, got Rock",
            "Argument 1 ($animal) expects Cat, got Dog",
        ],
    );
}

/// A `@method` tag's parameter has no native hint of its own.
#[test]
fn a_method_tag_parameter_typed_by_a_template_is_checked_as_bound() {
    let php = r#"<?php
final class Cat {}
final class Rock {}

/**
 * @template T of object
 * @method void add(T $animal)
 */
final class Pen {
    public function __call(string $name, array $arguments): mixed { return null; }
}

/** @param Pen<Cat> $pen */
function f(Pen $pen): void {
    $pen->add(new Cat());
    $pen->add(new Rock());
}
"#;
    let diags = collect_slow(php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        ["Argument 1 ($animal) expects Cat, got Rock"],
    );
}

/// `Type $x = null` takes `null` when only native types are checked too.
#[test]
fn a_null_default_makes_the_native_hint_nullable() {
    let php = r#"<?php
class Response {}
function send(Response $response = null): void {}
send(null);
send('x');
"#;
    let diags = docblock_type_mismatches(php, Some(false));
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        ["Argument 1 ($response) expects ?Response, got 'x'"],
    );
}

/// `self` and `parent` in a native hint name the classes of the declaration,
/// also where the docblock spells the type another way.
#[test]
fn relative_class_keywords_in_an_inherited_native_hint_keep_their_class() {
    let php = r#"<?php
class Base {}
class Brand {}
class Product {}
/** @template TModel */
class Factory extends Base {
    /** @param Factory $factory */
    public function has(self $factory): void {}
    /** @param Base $base */
    public function from(parent $base): void {}
}
/** @extends Factory<Brand> */
final class BrandFactory extends Factory {}
/** @extends Factory<Product> */
final class ProductFactory extends Factory {}

function f(BrandFactory $brands): void {
    $brands->has(new ProductFactory());
    $brands->from(new Base());
    $brands->has(new Base());
}
"#;
    for docblock_types in [None, Some(false)] {
        let diags = docblock_type_mismatches(php, docblock_types);
        assert_eq!(
            messages_with_code(&diags, "type_mismatch_argument"),
            ["Argument 1 ($factory) expects Factory, got Base"],
        );
    }
}

#[test]
fn a_string_type_with_an_argument_is_a_string() {
    let php = r#"<?php
enum Suit: string { case Hearts = 'h'; }
trait Greets {}
function text(string $s): void {}
function number(array $s): void {}
/**
 * @param enum-string<Suit> $enum
 * @param trait-string<Greets> $trait
 */
function f(string $enum, string $trait): void {
    text($enum);
    text($trait);
    number($enum);
}
"#;
    let diags = collect_slow(php);
    assert_eq!(
        messages_with_code(&diags, "type_mismatch_argument"),
        ["Argument 1 ($s) expects array, got enum-string<Suit>"],
    );
}

/// `Proxy<TKey, TModel>` prints the same in both classes, but only the one
/// whose `TModel` is bounded mixes in the members of `Model`.  Neither may
/// be read as the other, whichever is checked first.
#[test]
fn a_mixin_of_a_bounded_template_does_not_depend_on_what_was_checked_first() {
    let shared = r#"
class Model {
    /** @param array<string> $hidden */
    public function hide(array $hidden): void {}
}
/**
 * @template TKey
 * @template TValue
 * @mixin TValue
 */
class Proxy {
    public function __call(string $name, array $arguments): mixed { return null; }
}
"#;
    let bounded = r#"
/**
 * @template TKey of array-key
 * @template TModel of Model
 * @property-read Proxy<TKey, TModel> $each
 */
class Models {
    /** @var array<int, Proxy<TKey, TModel>> */
    public array $rows = [];
    /** @return Proxy<TKey, TModel> */
    public function proxy(): Proxy { return $this->rows[0]; }
    public function __get(string $name): mixed { return null; }
    public function check(int $bounded): void {
        $this->each->hide($bounded);
        $this->rows[0]->hide($bounded);
        $this->proxy()->hide($bounded);
        $each = $this->each;
        $each->hide($bounded);
        foreach ($this->rows as $row) { $row->hide($bounded); }
    }
}
"#;
    let unbounded = r#"
/**
 * @template TKey
 * @template TModel
 * @property-read Proxy<TKey, TModel> $each
 */
class Anything {
    public function __get(string $name): mixed { return null; }
    public function check(string $unbounded): void {
        $this->each->hide($unbounded);
        $each = $this->each;
        $each->hide($unbounded);
    }
}
"#;
    for [first, second] in [[bounded, unbounded], [unbounded, bounded]] {
        let diags = collect_slow(&format!("<?php\n{shared}{first}{second}"));
        assert_eq!(
            messages_with_code(&diags, "type_mismatch_argument"),
            ["Argument 1 ($hidden) expects array<string>, got int"; 5],
        );
    }
}

// ─── Output parameters of built-ins ─────────────────────────────────────────

#[test]
fn builtin_output_parameters_accept_any_value() {
    let php = r#"<?php
function test(string $data, string $key, \Socket $socket, \ZipArchive $zip): void {
    $signature = null;
    openssl_sign($data, $signature, $key);
    $received = null;
    socket_recv($socket, $received, 10, 0);
    $running = null;
    curl_multi_exec(curl_multi_init(), $running);
    $pipes = null;
    proc_open('ls', [], $pipes);
    $private = null;
    openssl_csr_new([], $private);
    $opsys = null;
    $attr = null;
    $zip->getExternalAttributesName('a', $opsys, $attr);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert!(!has_type_error(&diags), "got: {diags:?}");
}

#[test]
fn builtin_output_parameters_hold_the_written_type() {
    let php = r#"<?php
function takes_int(int $i): void {}
function test(string $data, string $key): void {
    $signature = null;
    openssl_sign($data, $signature, $key);
    strlen($signature);
    takes_int($signature);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert_eq!(diags.len(), 1, "got: {diags:?}");
    assert!(message_text(&diags[0].message).contains("expects int, got string"));
}

#[test]
fn by_reference_parameters_that_are_read_are_checked() {
    let php = r#"<?php
/** @param string $out */
function fill(&$out): void {}
function test(): void {
    $list = null;
    sort($list);
    $rows = null;
    array_multisort($rows);
    $out = null;
    fill($out);
}
"#;
    let diags = collect_with_full_stubs(php);
    assert_eq!(diags.len(), 3, "got: {diags:?}");
}

#[test]
fn intl_gregorian_calendar_takes_a_timezone_and_a_locale() {
    let php = r#"<?php
function test(): void {
    new IntlGregorianCalendar();
    new IntlGregorianCalendar(IntlTimeZone::createDefault(), 'en');
    new IntlGregorianCalendar(new DateTimeZone('UTC'));
    new IntlGregorianCalendar('Europe/Paris', null);
    new IntlGregorianCalendar(2026, 1, 1, 12, 0, 0);
}
"#;
    for check in [
        Backend::collect_argument_type_diagnostics,
        Backend::collect_argument_count_diagnostics,
    ] {
        let diags = collect_diagnostics_with(&create_test_backend_with_full_stubs(), php, check);
        assert!(diags.is_empty(), "got: {diags:?}");
    }

    let diags = collect_with_full_stubs("<?php\nnew IntlGregorianCalendar([], 'en');\n");
    assert!(has_type_error(&diags), "an array is no timezone");
}

#[test]
fn a_template_binds_from_an_argument_read_through_several_members() {
    let php = r#"<?php
class View {
    public int $selected = 0;
    public ?View $next = null;
}
class State {
    public View $view;
    /** @var View[] */
    public array $views = [];
    public function view(): View { return $this->view; }
}
class A { public int $value = 0; }
class B { public string $value = ''; }
/**
 * @template T
 * @param T $a
 * @param T $b
 */
function same($a, $b): void {}
function test(State $state, ?State $maybe, A|B $either, View $view, int $n): void {
    same(0, $state->view->selected);
    same(0, $state->view->next->selected);
    same(0, $state->view()->selected);
    same(0, $state->views[$view->selected]->selected);
    same(0, $maybe?->view->selected);
    same(0, $either->value);
    same(0, $n++);
    same(0, $state->view->selected--);
}
"#;
    let diags = collect(php);
    assert!(!has_type_error(&diags), "got: {diags:?}");
}

// ─── Values a check leaves ──────────────────────────────────────────────────

/// A `Closure(): string` in a union is the class `Closure`, so an
/// `instanceof` check takes it out of the union as it does a bare one.
#[test]
fn an_instanceof_closure_check_rules_out_a_closure_signature() {
    let php = r#"<?php
function take(string $s): void {}
function takeClosure(\Closure $c): void {}
/**
 * @param string|\Closure(): string $v
 * @param string|callable(): string $w
 */
function test($v, $w): void {
    take($v instanceof \Closure ? $v() : $v);
    if ($v instanceof \Closure) {
        takeClosure($v);
        return;
    }
    take($v);
    take($w instanceof \Closure ? 'a' : $w);
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "only a `callable`, which need not be a closure, is left: {messages:?}"
    );
}

/// The `@template` of a class is in scope in its methods, so an inline
/// `@var` naming it reads its bound the way a `@param` does.
#[test]
fn an_inline_var_tag_reads_the_whole_bound_of_a_class_template() {
    let php = r#"<?php
interface Contract {}
interface Named {}
function both(Contract&Named $s): void {}
/** @template T of Contract&Named */
abstract class Repository {
    /** @param iterable<object> $rows */
    public function test(iterable $rows, object $row): void {
        /** @var T $row */
        both($row);
        /** @var T $r */
        foreach ($rows as $r) {
            both($r);
        }
        /** @var T $copy */
        $copy = $row;
        both($copy);
    }
    /**
     * @template T of Contract
     * @param T $row
     */
    public function shadowed($row): void {
        /** @var T $copy */
        $copy = $row;
        both($copy);
    }
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "only the method's own `T` lacks `Named`: {messages:?}"
    );
}

/// A callback naming a type check and one testing a column of the row both
/// say what `array_filter()` keeps.
#[test]
fn array_filter_keeps_what_its_callback_tests() {
    let php = r#"<?php
/** @param list<int> $ids */
function ids(array $ids): void {}
/** @param list<array{string, int}> $rows */
function rows(array $rows): void {}
/**
 * @param list<?int> $ids
 * @param list<array{0: string, 1: ?int}> $rows
 */
function test(array $ids, array $rows): void {
    ids(array_values(array_filter($ids, is_int(...))));
    rows(array_values(array_filter($rows, fn (array $row): bool => $row[1] !== null)));
    rows(array_values(array_filter($rows, fn (array $row): bool => $row[1] > 5)));
}
"#;
    let messages = messages_with_code(&collect_with_full_stubs(php), "type_mismatch_argument");
    assert_eq!(
        messages.len(),
        1,
        "`> 5` proves nothing about the column: {messages:?}"
    );
}

/// The array handed to a call inside another call is the property as the
/// check above left it, not as it is declared.
#[test]
fn a_nested_call_reads_the_property_a_check_narrowed() {
    let php = r#"<?php
class Conditions {
    /** @var list<?string> */
    private array $parts = [];
    public function test(): void {
        array_map(fn (string $p): string => $p, array_values($this->parts));
        if (in_array(null, $this->parts, true)) {
            return;
        }
        array_map(fn (string $p): string => $p, array_values($this->parts));
    }
}
"#;
    let diags = collect_with_full_stubs(php);
    let lines: Vec<u32> = diags.iter().map(|d| d.range.start.line).collect();
    assert_eq!(lines, [5], "got: {diags:?}");
}

/// A method's own `@template T` is not the class's `T`, whichever way a class
/// comes by the method: only the call's arguments bind it.
#[test]
fn an_inherited_method_keeps_its_own_template_named_as_the_class_one() {
    let php = r#"<?php
class Order {}
class Animal {}
/** @template T of int */
class Base {
    /**
     * @template T of Order
     * @param class-string<T> $class
     * @return T
     */
    public function make(string $class) {}
    /**
     * @template T of object
     * @param class-string<T> $class
     * @phpstan-assert T $value
     */
    public function check(string $class, mixed $value): void {}
    /** @return T */
    public function own() {}
}
/** @template T */
interface Maker {
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function build(string $class);
}
/** @template T */
trait Makes {
    /**
     * @template T of object
     * @param class-string<T> $class
     * @return T
     */
    public function craft(string $class) {}
}
/** @extends Base<int> */
class Bound extends Base {}
class Unbound extends Base {}
/** @implements Maker<int> */
class Implementation implements Maker {
    /** @use Makes<int> */
    use Makes;
    public function build(string $class) {}
}
/** @mixin Base<int> */
class Forwarding {}
function order(Order $order): void {}
function none(null $none): void {}
function test(Bound $b, Unbound $u, Implementation $i, Forwarding $f, mixed $v, mixed $w): void {
    order($b->make(Order::class));
    order($u->make(Order::class));
    order($i->build(Order::class));
    order($i->craft(Order::class));
    order($f->make(Order::class));
    $b->check(Order::class, $v);
    order($v);
    $u->check(Order::class, $w);
    order($w);

    none($b->make(Order::class));
    none($u->make(Order::class));
    none($i->build(Order::class));
    none($i->craft(Order::class));
    none($f->make(Order::class));
    none($v);
    none($w);
    none($b->own());
    $b->make(Animal::class);
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    let mut expected = vec!["Argument 1 ($none) expects null, got Order"; 7];
    expected.push("Argument 1 ($none) expects null, got int");
    expected.push("Argument 1 ($class) expects class-string<Order>, got 'Animal'");
    assert_eq!(messages, expected);
}

/// A template a subclass binds its parent's to can share its name with one an
/// inherited method declares. The two are different parameters: the receiver
/// binds the class's, the arguments the method's.
#[test]
fn an_inherited_methods_template_does_not_capture_the_subclass_one() {
    let php = r#"<?php
class Order {}
/** @template T */
class Base {
    /**
     * @template U of object
     * @param class-string<U> $class
     * @param T $value
     * @return array{U, T}
     */
    public function pair(string $class, $value) {}
    /**
     * @template U of object
     * @param class-string<U> $class
     * @param T $expected
     * @phpstan-assert array{U, T} $value
     */
    public function check(string $class, $expected, mixed $value): void {}
    /**
     * @template U
     * @param U $value
     * @param T $other
     * @return (U is int ? array{U, T} : T)
     */
    public function pick($value, $other) {}
    /**
     * @template U
     * @param U $value
     * @return array{U, self}
     */
    public function withSelf($value) {}
}
/** @template T */
trait Pairs {
    /**
     * @template U of object
     * @param class-string<U> $class
     * @param T $value
     * @return array{U, T}
     */
    public function traitPair(string $class, $value) {}
}
/**
 * @template U
 * @extends Base<U>
 */
class Child extends Base {
    /** @use Pairs<U> */
    use Pairs;
}
/**
 * @template U
 * @template U2
 * @extends Child<U2>
 */
class GrandChild extends Child {}
/**
 * @template U
 * @extends Base<U>
 */
class Overriding extends Base {
    public function pair(string $class, $value) {}
}
/**
 * @template U
 * @extends Base<U>
 */
class Redeclaring extends Base {
    /**
     * @template U of object
     * @return list<U>
     */
    public function pair(string $class, $value) {
        return [new $class()];
    }
}
function none(null $none): void {}
/**
 * @param Child<int> $c
 * @param GrandChild<string, int> $g
 * @param Overriding<int> $o
 * @param Redeclaring<int> $r
 */
function test(Child $c, GrandChild $g, Overriding $o, Redeclaring $r, mixed $v): void {
    none($r->pair(Order::class, 5));
    none($c->pair(Order::class, 5));
    none($g->pair(Order::class, 5));
    none($o->pair(Order::class, 5));
    none($c->traitPair(Order::class, 5));
    none($c->pick(1.5, 5));
    none($c->pick(5, 6));
    none($c->withSelf('a'));
    $c->check(Order::class, 5, $v);
    none($v);
    $c->pair(Order::class, 'x');
}
/**
 * @template U
 * @param Base<U> $b
 * @param U $u
 */
function generic(Base $b, $u): void {
    none($b->pair(Order::class, $u));
}
"#;
    let messages = messages_with_code(&collect(php), "type_mismatch_argument");
    let none = |got: &str| format!("Argument 1 ($none) expects null, got {got}");
    assert_eq!(
        messages,
        [
            none("list<Order>"),
            none("array{Order, int}"),
            none("array{Order, int}"),
            none("array{Order, int}"),
            none("array{Order, int}"),
            none("int"),
            none("array{5, int}"),
            none("array{'a', Base<int>}"),
            none("array{Order, int}"),
            "Argument 2 ($value) expects int, got 'x'".to_string(),
            none("array{Order, U}"),
        ]
    );
}

/// A masked or shifted value fits any parameter that takes every value the
/// mask leaves, whether it is written as a range or as the values themselves.
#[test]
fn a_masked_int_fits_the_values_the_mask_leaves() {
    let php = r#"<?php
/** @param int<0, max> $size */
function show(int $size): void {}
/** @param 0|1|2|3 $level */
function level(int $level): void {}
/** @param int<0, max> $bits */
function test(int $any, int $bits): void {
    show($any & 0x3fff);
    show($bits >> 14);
    level($any & 3);
    show($any >> 14);
    level($any & 7);
}
"#;
    assert_eq!(
        messages_with_code(&collect(php), "type_mismatch_argument"),
        [
            "Argument 1 ($size) expects int<0, max>, got int",
            "Argument 1 ($level) expects 0|1|2|3, got int<0, 7>",
        ]
    );
}

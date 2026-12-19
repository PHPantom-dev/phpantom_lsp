//! Integration tests for builtins whose return type is decided by an
//! argument.
//!
//! The stubs can only declare the union of every shape a function can return,
//! so a call that provably takes one branch still carries the others. Each
//! test here pins one such function to the branch its arguments select, and
//! checks that a call whose argument cannot be pinned down keeps both.

use crate::common::{assert_assigned_types, create_test_backend_with_full_stubs, hover_at};
use tower_lsp_server::gen_lsp_types::*;

/// Assert the type of each assignment in `content`, keyed by the variable it
/// assigns to. Line numbers are found by scanning for `$name = `.
/// `pathinfo()` only returns the component array for the all-elements form:
/// every other flag asks for one part and gets a string. `PATHINFO_ALL` is
/// the parameter's default, so the one-argument call takes the array branch.
#[test]
fn pathinfo_returns_a_string_for_a_single_component() {
    const SHAPE: &str =
        "array{dirname?: string, basename: string, extension?: string, filename: string}";
    let content = r#"<?php
function probe(string $path, int $flags): void {
    $all = pathinfo($path);
    $allExplicit = pathinfo($path, PATHINFO_ALL);
    $filename = pathinfo($path, PATHINFO_FILENAME);
    $extension = pathinfo($path, \PATHINFO_EXTENSION);
    $unknown = pathinfo($path, $flags);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$all", SHAPE),
            ("$allExplicit", SHAPE),
            ("$filename", "string"),
            ("$extension", "string"),
            ("$unknown", &format!("{SHAPE}|string")),
        ],
    );
}

/// `print_r()` returns the rendered string only when asked to; otherwise it
/// prints and reports that it did. The declared `string|bool` carries a
/// `false` php-src never returns.
#[test]
fn print_r_returns_a_string_only_when_asked_to() {
    let content = r#"<?php
function probe(mixed $value, bool $capture): void {
    $printed = print_r($value);
    $rendered = print_r($value, true);
    $notRendered = print_r($value, false);
    $unknown = print_r($value, $capture);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$printed", "true"),
            ("$rendered", "string"),
            ("$notRendered", "true"),
            ("$unknown", "string|true"),
        ],
    );
}

/// `hrtime(true)` is a number; the `[seconds, nanoseconds]` pair is what the
/// default form returns.
#[test]
fn hrtime_follows_its_as_number_argument() {
    let content = r#"<?php
function probe(bool $asNumber): void {
    $number = hrtime(true);
    $pair = hrtime();
    $pairExplicit = hrtime(false);
    $unknown = hrtime($asNumber);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$number", "int<1, max>|float"),
            ("$pair", "array{int<1, max>, int<0, 999999999>}"),
            ("$pairExplicit", "array{int<1, max>, int<0, 999999999>}"),
            (
                "$unknown",
                "int<1, max>|float|array{int<1, max>, int<0, 999999999>}",
            ),
        ],
    );
}

/// `microtime()`'s stub carries `#[TypeContract(true: 'float', false:
/// 'string')]`, which says exactly which branch each call takes.
#[test]
fn microtime_follows_its_as_float_argument() {
    let content = r#"<?php
function probe(bool $asFloat): void {
    $seconds = microtime(true);
    $text = microtime();
    $unknown = microtime($asFloat);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$seconds", "float"),
            ("$text", "non-falsy-string"),
            ("$unknown", "float|non-falsy-string"),
        ],
    );
}

/// Only the no-argument `getenv()` returns the whole environment.
#[test]
fn getenv_returns_the_environment_only_without_a_name() {
    let content = r#"<?php
function probe(string $name): void {
    $one = getenv('HOME');
    $all = getenv();
    $named = getenv($name);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$one", "string|false"),
            ("$all", "array<string, string>"),
            ("$named", "string|false"),
        ],
    );
}

/// `mb_convert_encoding()` answers in the shape it was handed, like the
/// replace family, and only fails when it has to detect the source encoding
/// among several.
#[test]
fn mb_convert_encoding_follows_its_subject() {
    let content = r#"<?php
/**
 * @param list<string> $lines
 */
function probe(string $text, array $lines, mixed $anything): void {
    $one = mb_convert_encoding($text, 'UTF-8');
    $many = mb_convert_encoding($lines, 'UTF-8');
    $unknown = mb_convert_encoding($anything, 'UTF-8');
    $detected = mb_convert_encoding($text, 'UTF-8', 'UTF-8,ISO-8859-1');
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$one", "string"),
            ("$many", "list<string>"),
            ("$unknown", "array|string"),
            ("$detected", "string|false"),
        ],
    );
}

/// `abs()` returns the type it was given; the declared `int|float` leaves an
/// `int` argument's result carrying a `float` branch that cannot happen.
#[test]
fn abs_returns_the_type_it_was_given() {
    let content = r#"<?php
function probe(int $i, float $f, mixed $anything): void {
    $whole = abs($i);
    $fractional = abs($f);
    $unknown = abs($anything);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$whole", "int<0, max>"),
            ("$fractional", "float"),
            ("$unknown", "float|int<0, max>"),
        ],
    );
}

/// `SimpleXMLElement::asXML()` / `saveXML()` serialise to a string without a
/// filename and report success with one. The declared `string|bool` splits
/// neither result.
#[test]
fn simple_xml_element_serialisers_follow_their_filename() {
    let content = r#"<?php
function probe(\SimpleXMLElement $xml, string $path): void {
    $serialised = $xml->asXML();
    $written = $xml->saveXML('/tmp/out.xml');
    $writtenToPath = $xml->asXML($path);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$serialised", "string|false"),
            ("$written", "bool"),
            ("$writtenToPath", "bool"),
        ],
    );
}

/// `str_replace()`'s conditional return is decided by the subject's type,
/// which means the subject expression has to resolve to one. A `??` argument
/// came back untyped and left the call carrying both branches.
#[test]
fn a_coalesce_argument_decides_a_conditional_return() {
    let content = r#"<?php
/**
 * @param array<string, string> $rows
 */
function probe(?string $error, ?array $rows, string $fallback): void {
    $coalesced = str_replace('Error: ', '', $error ?? '');
    $chained = str_replace('Error: ', '', $error ?? $fallback);
    $arrayArm = str_replace('Error: ', '', $rows ?? []);
    $eitherArm = str_replace('Error: ', '', $error ?? $rows);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$coalesced", "string"),
            ("$chained", "string"),
            ("$arrayArm", "array<string, string>"),
            ("$eitherArm", "array<array-key, string>|string"),
        ],
    );
}

/// `max()`/`min()` hand back one of the values they were given: an element of
/// a single iterable argument, or one of the arguments themselves. The stubs
/// can only say `mixed`, which lets any result through unchecked.
#[test]
fn min_and_max_answer_with_the_values_they_compare() {
    let content = r#"<?php
/**
 * @param list<string> $names
 * @param array<int, float> $weights
 */
function probe(array $names, array $weights, int $count, mixed $anything): void {
    $letter = max("a", "b");
    $widest = max($names);
    $mixedNumbers = min(1, 2.5);
    $lightest = min($weights);
    $bounded = max($count, 0);
    $capped = min($count, 10);
    $unknown = max($anything, $anything);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$letter", "string"),
            ("$widest", "string"),
            ("$mixedNumbers", "1"),
            ("$lightest", "float"),
            ("$bounded", "int<0, max>"),
            ("$capped", "int<min, 10>"),
            ("$unknown", "mixed"),
        ],
    );
}

/// Two more `max()`/`min()` pitfalls beyond picking the right branch:
///
/// 1. `max($t, filemtime('a'))` must not double the `int` argument into the
///    result nor degrade `filemtime()`'s `false` arm to `bool` — a
///    `?:`/`!==` check downstream depends on the exact `false`.
/// 2. A `max()` call whose argument is an arithmetic expression must still
///    resolve to an `int` so a write key built from it (`$result[$line]`)
///    keeps `int<0, max>` rather than widening to `int|string`, in both a
///    top-level function and a class method.
#[test]
fn min_and_max_preserve_false_and_do_not_poison_array_keys() {
    let content = r#"<?php
function track(int $t): void {
    $m = max($t, filemtime('a'));
    $safe = max($t, filemtime('a')) ?: 0;
}

function linesFn(int $a, int $b = 0): array {
    $line = max($a - 1 - $b, 0);
    $result = [];
    $result[$line] = 'x';
    return $result;
}

final class Excerpt {
    public function lines(int $a, int $b = 0): array {
        $line = max($a - 1 - $b, 0);
        $result = [];
        $result[$line] = 'x';
        return $result;
    }
}
"#;
    assert_assigned_types(content, &[("$m", "int|false"), ("$safe", "int")]);

    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///max_min_array_key.php";
    let mut checked = 0;
    for (line, text) in content.lines().enumerate() {
        let Some(col) = text.find("$result;") else {
            continue;
        };
        let hover = hover_at(&backend, uri, content, line as u32, col as u32 + 1)
            .unwrap_or_else(|| panic!("no hover on line {line}"));
        let Contents::MarkupContent(markup) = &hover.contents else {
            panic!("Expected MarkupContent");
        };
        let got = markup
            .value
            .lines()
            .find_map(|l| l.split_once(" = ").map(|(_, ty)| ty.trim().to_string()))
            .unwrap_or_else(|| panic!("no assignment in hover on line {line}: {}", markup.value));
        assert_eq!(
            &got, "non-empty-array<int<0, max>, 'x'>",
            "$result on line {line}"
        );
        checked += 1;
    }
    assert_eq!(
        checked, 2,
        "expected to check both the function and the method"
    );
}

/// `var_export()` renders to a string only for the `$return = true` form; the
/// default prints and hands back nothing at all.
#[test]
fn var_export_returns_a_string_only_when_asked_to() {
    let content = r#"<?php
function probe(mixed $value, bool $capture): void {
    $printed = var_export($value);
    $rendered = var_export($value, true);
    $notRendered = var_export($value, false);
    $unknown = var_export($value, $capture);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$printed", "null"),
            ("$rendered", "string"),
            ("$notRendered", "null"),
            ("$unknown", "string|null"),
        ],
    );
}

/// `mb_internal_encoding()` and `version_compare()` are both two functions
/// wearing one name: the reader and the writer, and the comparator and the
/// predicate. Which one a call gets is decided by the optional argument.
#[test]
fn getter_setter_builtins_follow_their_optional_argument() {
    let content = r#"<?php
function probe(string $a, string $b, ?string $op, ?string $enc): void {
    $current = mb_internal_encoding();
    $changed = mb_internal_encoding('UTF-8');
    $eitherEncoding = mb_internal_encoding($enc);
    $ordering = version_compare($a, $b);
    $satisfied = version_compare($a, $b, '>=');
    $eitherCompare = version_compare($a, $b, $op);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$current", "string"),
            ("$changed", "true"),
            ("$eitherEncoding", "string|bool"),
            ("$ordering", "-1|0|1"),
            ("$satisfied", "bool"),
            ("$eitherCompare", "-1|0|1|bool"),
        ],
    );
}

/// The APCu key functions answer a single key with a `bool` and an array of
/// keys with a per-key report.
#[test]
fn apcu_key_functions_follow_their_key_argument() {
    let content = r#"<?php
function probe(string $key, array $keys, array $values, string|array $either, APCUIterator $it): void {
    $stored = apcu_store($key, 1);
    $storeFailures = apcu_store($values);
    $eitherStore = apcu_store($either, 1);
    $added = apcu_add($key, 1);
    $deleted = apcu_delete($key);
    $deletedByIterator = apcu_delete($it);
    $deleteFailures = apcu_delete($keys);
    $exists = apcu_exists($key);
    $existing = apcu_exists($keys);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$stored", "bool"),
            ("$storeFailures", "array<array-key, int>"),
            ("$eitherStore", "array<array-key, int>|bool"),
            ("$added", "bool"),
            ("$deleted", "bool"),
            ("$deletedByIterator", "bool"),
            ("$deleteFailures", "list<string>"),
            ("$exists", "bool"),
            ("$existing", "array<array-key, true>"),
        ],
    );
}

/// The `scanf` family collects into an array or reports how many
/// by-reference targets it filled, decided by whether any were passed. The
/// deciding parameter is the variadic itself, so presence is the whole
/// question — the first target's own type says nothing.
#[test]
fn scanf_family_follows_its_out_parameters() {
    let content = r#"<?php
function probe(string $text, string $format, $stream): void {
    $collected = sscanf($text, $format);
    $assigned = sscanf($text, $format, $day, $month);
    $collectedFromFile = fscanf($stream, $format);
    $assignedFromFile = fscanf($stream, $format, $field);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$collected", "array|null"),
            ("$assigned", "int"),
            ("$collectedFromFile", "array|false|null"),
            ("$assignedFromFile", "int|false"),
        ],
    );
}

/// `range()` over literal arguments builds the values PHP builds: integers
/// stay integral, a fractional bound or step makes every value a float, two
/// strings that are not numbers (or are single digits) count through their
/// first bytes, and a combination PHP rejects builds nothing. A long range,
/// or bounds that are not literals, still decide what the values are.
#[test]
fn range_elements_follow_all_of_its_bounds() {
    let content = r#"<?php
/** @param int<1, 9> $digit */
function probe(mixed $unknown, int $digit, string $text): void {
    $ints = range(1, 10);
    $steppedInts = range(0, 10, 2);
    $down = range(5, 1, -2);
    $wholeFloatStep = range(1, 3, 2.0);
    $floats = range(1.0, 2.0);
    $fractionalStep = range(0, 1, 0.25);
    $fractionalString = range('1.5', 3);
    $chars = range('a', 'e', 2);
    $digits = range('1', '3');
    $multiByte = range('aa', 'cc');
    $charAndNumber = range('A', 3);
    $empty = range(2, '', 2);
    $fractionalStepOverInts = range(1, 4, 1.5);
    $oneOrTwo = range(1, $unknown ? 1 : 2);
    $long = range(0, 100);
    $longChars = range('!', '~');
    $bounded = range($digit, 20);
    $fromText = range($text, 'z');
    $rejected = range(1, 5, -1);
    $everyInt = range(PHP_INT_MIN, PHP_INT_MAX);
    $afterEveryInt = range($digit, 20);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$everyInt", "non-empty-list<int>"),
            ("$afterEveryInt", "non-empty-list<int<1, 20>>"),
            ("$ints", "array{1, 2, 3, 4, 5, 6, 7, 8, 9, 10}"),
            ("$steppedInts", "array{0, 2, 4, 6, 8, 10}"),
            ("$down", "array{5, 3, 1}"),
            ("$wholeFloatStep", "array{1, 3}"),
            ("$floats", "array{1.0, 2.0}"),
            ("$fractionalStep", "array{0.0, 0.25, 0.5, 0.75, 1.0}"),
            ("$fractionalString", "array{1.5, 2.5}"),
            ("$chars", "array{'a', 'c', 'e'}"),
            ("$digits", "array{'1', '2', '3'}"),
            ("$multiByte", "array{'a', 'b', 'c'}"),
            ("$charAndNumber", "array{0, 1, 2, 3}"),
            ("$empty", "array{2, 0}"),
            ("$fractionalStepOverInts", "array{1.0, 2.5, 4.0}"),
            ("$oneOrTwo", "array{0: 1, 1?: 2}"),
            ("$long", "non-empty-list<int<0, 100>>"),
            ("$longChars", "non-empty-list<non-empty-string>"),
            ("$bounded", "non-empty-list<int<1, 20>>"),
            ("$fromText", "non-empty-list<int|float|string>"),
            ("$rejected", "non-empty-list<int<1, 5>>"),
        ],
    );
}

/// A literal `array_fill()` counts its keys up from the start, a negative one
/// too since PHP 8. One that would need a key past `PHP_INT_MAX` throws, as
/// does a negative count.
#[test]
fn array_fill_keys_count_up_from_the_start() {
    let content = r#"<?php
function probe(): void {
    $fromFive = array_fill(5, 2, 1);
    $negative = array_fill(-3, 3, 'x');
    $lastKey = array_fill(PHP_INT_MAX, 1, 'a');
    $pastLastKey = array_fill(PHP_INT_MAX, 2, 'a');
    $negativeCount = array_fill(0, -1, 'c');
    $after = array_fill(0, 2, 'b');
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$fromFive", "array{5: 1, 6: 1}"),
            ("$negative", "array{-3: 'x', -2: 'x', -1: 'x'}"),
            ("$lastKey", "array{9223372036854775807: 'a'}"),
            ("$pastLastKey", "never"),
            ("$negativeCount", "never"),
            ("$after", "array{'b', 'b'}"),
        ],
    );
}

/// An escaped character is copied into a formatted date as written, and a
/// backslash that ends the format copies the NUL byte after it, so the
/// result is not empty.
#[test]
fn date_copies_escaped_characters() {
    let content = r#"<?php
function probe(): void {
    $escaped = date('\Y\-\m');
    $trailing = date('\\');
}
"#;
    assert_assigned_types(
        content,
        &[("$escaped", "'Y-m'"), ("$trailing", "non-falsy-string")],
    );
}

/// `array_reduce()` only answers `null` for the one case that produces it: an
/// empty array with no initial value. Seeding the accumulator rules it out.
#[test]
fn array_reduce_drops_null_when_it_is_seeded() {
    let content = r#"<?php
/** @param list<int> $numbers */
function probe(array $numbers): void {
    $seeded = array_reduce($numbers, static fn (int $carry, int $n): int => $carry + $n, 0);
    $unseeded = array_reduce($numbers, static fn (?int $carry, int $n): int => (int) $carry + $n);
}
"#;
    assert_assigned_types(content, &[("$seeded", "int"), ("$unseeded", "int|null")]);
}

/// A callback named by an array callable or a callable string reduces to
/// what the method or function it names returns.
#[test]
fn array_reduce_binds_carry_from_named_callbacks() {
    let content = r#"<?php
function sum(?int $carry, int $n): int { return (int) $carry + $n; }
class C {
    /** @return array<string> */
    public static function collect($carry, $item) { return []; }
    /** @param list<int> $numbers */
    public static function probe(array $numbers): void {
        $viaStatic = array_reduce($numbers, [static::class, 'collect']);
        $viaClass = array_reduce($numbers, [C::class, 'collect']);
        $viaString = array_reduce($numbers, 'sum');
        $viaStaticString = array_reduce($numbers, 'C::collect');
    }
    /** @return list<int> */
    public function gather($carry, $item) { return []; }
    /** @param list<int> $numbers */
    public function probeInstance(array $numbers): void {
        $viaThis = array_reduce($numbers, [$this, 'gather']);
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$viaStatic", "array<string>|null"),
            ("$viaClass", "array<string>|null"),
            ("$viaString", "int|null"),
            ("$viaStaticString", "array<string>|null"),
            ("$viaThis", "list<int>|null"),
        ],
    );
}

/// Reducing an array that cannot be empty runs the callback at least once,
/// so the `null` an empty array would produce cannot happen.
#[test]
fn array_reduce_drops_null_for_a_non_empty_array() {
    let content = r#"<?php
/**
 * @param non-empty-list<int> $numbers
 * @param list<int> $maybe
 */
function probe(array $numbers, array $maybe): void {
    $reduced = array_reduce($numbers, static fn (?int $carry, int $n): int => (int) $carry + $n);
    if ($maybe !== []) {
        $checked = array_reduce($maybe, static fn (?int $carry, int $n): int => (int) $carry + $n);
    }
}
"#;
    assert_assigned_types(content, &[("$reduced", "int"), ("$checked", "int")]);
}

/// A string builtin handed literals produces a literal, one per
/// alternative the subject can be. The stub's bare `string` is what the
/// function can return in general, not what this call returns, and a
/// caller checking the result against a literal union needs the
/// difference.
#[test]
fn string_builtins_fold_the_literals_they_are_handed() {
    let content = r#"<?php
function probe(bool $flag, string $unknown): void {
    $kind = $flag ? 'Interface' : 'Trait';
    $lowered = strtolower($kind);
    $shouted = strtoupper('hello');
    $titled = ucfirst('hello');
    $trimmed = trim('  padded  ');
    $swapped = str_replace('_', '-', 'a_b');
    $unfoldable = strtolower($unknown);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$lowered", "'interface'|'trait'"),
            ("$shouted", "'HELLO'"),
            ("$titled", "'Hello'"),
            ("$trimmed", "'padded'"),
            ("$swapped", "'a-b'"),
            ("$unfoldable", "lowercase-string"),
        ],
    );
}

/// A constant's value in the stubs describes the machine the stubs came
/// from, so folding a builtin over one would turn an
/// environment-dependent answer into a literal the engine then treats as
/// certain. The declared type, refined only by what the function itself
/// guarantees, is the honest answer there.
#[test]
fn a_string_builtin_over_a_constant_keeps_its_declared_type() {
    let content = r#"<?php
function probe(string $path): void {
    $normalised = str_replace(DIRECTORY_SEPARATOR, '/', $path);
    $os = strtolower(PHP_OS);
}
"#;
    assert_assigned_types(
        content,
        &[("$normalised", "string"), ("$os", "lowercase-string")],
    );
}

/// A string builtin handed values that are not literals can still be
/// known to return a refinement of `string`: what its arguments decide
/// survives the call instead of collapsing to the stub's `string`.
#[test]
fn string_builtins_return_the_refinement_their_arguments_decide() {
    let content = r#"<?php
/** @param non-empty-string $name */
function probe(string $u, float $x, int $n, string $name): void {
    $key = sprintf('key-%s', $u);
    $zeroed = \sprintf('0%s', $u);
    $digits = sprintf('%d', $n);
    $plain = sprintf('%s%s', $u, $u);
    $amount = number_format($x, 2, '.', '');
    $grouped = number_format($x, 2);
    $lower = strtolower($u);
    $upperName = mb_strtoupper($name);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$key", "non-falsy-string"),
            ("$zeroed", "non-empty-string"),
            ("$digits", "numeric-string"),
            ("$plain", "string"),
            ("$amount", "numeric-string"),
            ("$grouped", "string"),
            ("$lower", "lowercase-string"),
            ("$upperName", "non-empty-string&uppercase-string"),
        ],
    );
}

/// A string's case and emptiness survive its use as an array key, so a
/// map keyed by `strtolower()` matches an `array<lowercase-string, …>`
/// declaration rather than collapsing to `array<string, …>`.
#[test]
fn an_array_keyed_by_a_refined_string_keeps_the_refinement() {
    let content = r#"<?php
/**
 * @param list<string> $names
 * @param list<non-falsy-string> $labels
 */
function probe(array $names, array $labels): void {
    $byName = [];
    foreach ($names as $name) {
        $byName[strtolower($name)] = $name;
    }
    $byLabel = [];
    foreach ($labels as $label) {
        $byLabel[strtolower($label)] = $label;
    }
    $names = $byName;
    $labels = $byLabel;
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$names", "array<lowercase-string, string>"),
            (
                "$labels",
                "array<lowercase-string&non-falsy-string, non-falsy-string>",
            ),
        ],
    );
}

/// `pow()`'s `object` branch belongs to the operator-overloading extensions
/// (GMP, BCMath); two numbers can only produce a number. Only an operand
/// that *is* one of those objects brings the object back, as its own class — an operand nobody
/// typed is no evidence for it, and unioning the branch back in for every
/// such call would report an `object` where the code returns a number.
#[test]
fn pow_reports_an_object_only_for_an_operand_that_is_one() {
    let content = r#"<?php
function probe(int $n, float $f, mixed $anything, \GMP $gmp): void {
    $ints = pow(2, 3);
    $mixedNumeric = pow($n, $f);
    $untyped = pow($anything, 2);
    $overloaded = pow($gmp, 2);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$ints", "8"),
            ("$mixedNumeric", "float"),
            ("$untyped", "int|float"),
            ("$overloaded", "GMP"),
        ],
    );
}

/// `ini_get()` reports `false` for a directive that is not set, which the
/// core directives always are. Anything outside that list keeps the union.
#[test]
fn ini_get_drops_false_for_directives_php_always_defines() {
    let content = r#"<?php
function probe(string $option): void {
    $limit = ini_get('memory_limit');
    $timezone = ini_get('date.timezone');
    $precision = ini_get('precision');
    $extensionOption = ini_get('xdebug.mode');
    $either = ini_get($option);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$limit", "string"),
            ("$timezone", "string"),
            ("$precision", "string"),
            ("$extensionOption", "string|false"),
            ("$either", "string|false"),
        ],
    );
}

/// `get_class()` names the class of the object it was handed, and
/// `ReflectionClass::getInterfaceNames()` names classes too. Both are
/// declared as plain strings, which loses the one thing the call establishes.
#[test]
fn class_naming_builtins_keep_their_class_string() {
    let content = r#"<?php
class Widget {}
function probe(Widget $widget, object $anything, \ReflectionClass $reflection): void {
    $exact = get_class($widget);
    $any = get_class($anything);
    $interfaces = $reflection->getInterfaceNames();
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$exact", "class-string<Widget>"),
            ("$any", "class-string<object>"),
            ("$interfaces", "list<class-string>"),
        ],
    );
}

/// `func_get_args()` always returns the arguments as a list.
#[test]
fn func_get_args_returns_a_list() {
    let content = r#"<?php
function probe($x = null): void {
    $args = func_get_args();
}
"#;
    assert_assigned_types(content, &[("$args", "list<mixed>")]);
}

/// The request-header readers always build an array; none of the SAPIs
/// that define them returns `false`.
#[test]
fn request_header_readers_return_an_array() {
    let content = r#"<?php
function probe(): void {
    $headers = getallheaders();
    $apache = apache_request_headers();
}
"#;
    assert_assigned_types(content, &[("$headers", "array"), ("$apache", "array")]);
}

/// A `mysqli` row read by column name maps each name to its value, a
/// fetch of every row lists them, and a function's parameters come as a
/// list.
#[test]
fn row_readers_and_parameter_lists_say_what_they_hold() {
    let content = r#"<?php
function probe(mysqli_result $result, ReflectionMethod $method): void {
    $row = $result->fetch_assoc();
    $rows = $result->fetch_all();
    $procedural = mysqli_fetch_assoc($result);
    $everyRow = mysqli_fetch_all($result);
    $params = $method->getParameters();
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$row", "array<string, float|int|string|null>|false|null"),
            ("$rows", "list<array>"),
            (
                "$procedural",
                "array<string, float|int|string|null>|false|null",
            ),
            ("$everyRow", "list<array>"),
            ("$params", "list<ReflectionParameter>"),
        ],
    );
}

/// `array_shift()` and `array_pop()` take the entry at their end of a shape
/// and leave the rest behind, renumbering the integer keys only for a
/// shift. An optional entry at that end may be the one taken, or may be
/// missing, in which case the call reaches past it.
#[test]
fn removers_take_the_entry_at_their_end_of_a_shape() {
    let content = r#"<?php
/** @param array{a?: int, b: string} $maybe */
function probe(array $maybe): void {
    $list = [1, 2, 3];
    $first = array_shift($list);
    $shifted = $list;
    $last = array_pop($list);
    $popped = $list;
    $keyed = ['a' => 'x', 5 => true, 9 => 1.5];
    array_shift($keyed);
    $renumbered = $keyed;
    $either = array_shift($maybe);
    $none = [];
    $nothing = array_pop($none);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$first", "1"),
            ("$shifted", "array{2, 3}"),
            ("$last", "3"),
            ("$popped", "array{2}"),
            ("$renumbered", "array{true, 1.5}"),
            ("$either", "int|string"),
            ("$nothing", "null"),
        ],
    );
}

/// Sorting reorders an array without changing which values it holds. The
/// sorts that renumber turn it into a list of the same values, the ones
/// that keep keys leave it as it was, and an empty array stays empty.
#[test]
fn sorts_keep_the_values_they_reorder() {
    let content = r#"<?php
/** @param array<string, int> $scores */
function probe(array $scores): void {
    $keyed = ['b' => 5, 'a' => 8];
    sort($keyed);
    $sorted = $keyed;
    rsort($scores);
    $ranked = $scores;
    $empty = [];
    sort($empty);
    $stillEmpty = $empty;
    $none = [];
    ksort($none);
    $stillNone = $none;
    $byKey = ['b' => 5, 'a' => 8];
    ksort($byKey);
    $kept = $byKey;
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$sorted", "non-empty-list<5|8>"),
            ("$ranked", "list<int>"),
            ("$stillEmpty", "array{}"),
            ("$stillNone", "array{}"),
            ("$kept", "array{b: 5, a: 8}"),
        ],
    );
}

/// With a single array, `array_map` keeps every key and replaces each value
/// with what the callback returns for it, so a shape stays a shape. A
/// `void` callback's result is stored as `null`.
#[test]
fn array_map_over_a_shape_keeps_its_keys() {
    let content = r#"<?php
function probe(): void {
    $ints = array_map(fn (int $i): int => $i, [1, 2, 3]);
    $keyed = array_map(fn (string $x) => new RuntimeException($x), ['c' => '']);
    $mixed = array_map(fn ($v) => $v, ['a' => 1, 'b' => 'x']);
    $nulls = array_map((new SplQueue())->enqueue(...), [1, 2]);
    /** @var list<int> $list */
    $list = [];
    $voids = array_map((new SplQueue())->enqueue(...), $list);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$ints", "array{1, 2, 3}"),
            ("$keyed", "array{c: RuntimeException}"),
            ("$mixed", "array{a: 1, b: 'x'}"),
            ("$nulls", "array{null, null}"),
            ("$voids", "list<null>"),
        ],
    );
}

/// A callback whose own type is a `callable(…): T` maps each element to
/// `T`, including Psalm's `callable(...mixed): T` spelling and a
/// first-class callable made from a closure variable.
#[test]
fn array_map_with_a_callable_typed_callback() {
    let content = r#"<?php
/**
 * @template T
 * @param class-string<T> $className
 * @return callable(...mixed): T
 */
function maker(string $className) { return fn () => new $className(); }

function probe(): void {
    $maker = maker(stdClass::class);
    $made = array_map($maker, ['abc']);
    $inline = array_map(maker(stdClass::class), ['abc']);
    $square = fn (int $value): int => $value * $value;
    $squares = array_map($square(...), [1, 2, 3]);
    $wrapped = $square(...);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$maker", "callable(mixed...): stdClass"),
            ("$made", "array{stdClass}"),
            ("$inline", "array{stdClass}"),
            ("$squares", "array{int, int, int}"),
            ("$wrapped", "Closure(int): int"),
        ],
    );
}

/// A loop body is walked until the variables settle, which a shape that
/// loses an entry on every pass never does, so a removal inside one leaves
/// the container the shape describes.
#[test]
fn a_removal_in_a_loop_leaves_the_container() {
    let content = r#"<?php
function probe(): void {
    $queue = [1, 2, 3];
    while (rand(0, 1)) {
        array_shift($queue);
        $inLoop = $queue;
    }
}
"#;
    assert_assigned_types(content, &[("$inLoop", "list<1|2|3>")]);
}

/// The pointer functions take their array by reference only to move its
/// internal pointer, so the variable keeps the value it had.
#[test]
fn pointer_functions_leave_the_array_alone() {
    let content = r#"<?php
function probe(): void {
    $empty = [];
    reset($empty);
    next($empty);
    $stillEmpty = $empty;
    $pair = ['a' => 1, 'b' => 2];
    if (end($pair)) {
        $unchanged = $pair;
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$stillEmpty", "array{}"),
            ("$unchanged", "array{a: 1, b: 2}"),
        ],
    );
}

/// The first and last key of a shape are known from its literal keys, down
/// to the optional entries that may or may not stand in front of them. A
/// PHPDoc shape does not say which order its keys come in, so any of them
/// can be at either end.
#[test]
fn end_keys_of_a_shape_are_its_literal_keys() {
    let content = r#"<?php
/**
 * @param array{x?: int} $sparse
 * @param array{a?: int, b: int, c?: int} $declared
 */
function probe(bool $f, bool $g, array $sparse, array $declared): void {
    $partial = [];
    if ($f) {
        $partial['a'] = 1;
    }
    $partial['b'] = 2;
    if ($g) {
        $partial['c'] = 3;
    }
    $first = array_key_first($partial);
    $last = array_key_last($partial);
    $maybe = array_key_first($sparse);
    $keys = array_keys($partial);
    $anyFirst = array_key_first($declared);
    $anyLast = array_key_last($declared);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$first", "'a'|'b'"),
            ("$last", "'c'|'b'"),
            ("$maybe", "'x'|null"),
            ("$keys", "list<'a'|'b'|'c'>"),
            ("$anyFirst", "'a'|'b'|'c'"),
            ("$anyLast", "'c'|'b'|'a'"),
        ],
    );
}

/// The length of a literal string is a literal too.
#[test]
fn strlen_of_a_literal_is_folded() {
    let content = r#"<?php
function probe(bool $flag): void {
    $three = strlen('abc');
    $either = mb_strlen($flag ? 'ab' : 'abcd');
    $withEncoding = mb_strlen('abc', 'UTF-8');
}
"#;
    assert_assigned_types(
        content,
        &[("$three", "3"), ("$either", "2|4"), ("$withEncoding", "3")],
    );
}

/// `filter_var()` is declared `mixed`, but the filter decides what a
/// successful call returns and the flags decide what a failed one does.
#[test]
fn filter_var_returns_what_its_filter_produces() {
    let content = r#"<?php
function probe(mixed $v, int $filter): void {
    $raw = filter_var($v);
    $int = filter_var($v, FILTER_VALIDATE_INT);
    $positive = filter_var($v, FILTER_VALIDATE_INT, ['options' => ['min_range' => 1]]);
    $bounded = filter_var($v, FILTER_VALIDATE_INT, ['options' => ['min_range' => 1, 'max_range' => 10]]);
    $float = filter_var($v, FILTER_VALIDATE_FLOAT, ['flags' => FILTER_NULL_ON_FAILURE]);
    $bool = filter_var($v, FILTER_VALIDATE_BOOL);
    $nullableBool = filter_var($v, FILTER_VALIDATE_BOOLEAN, FILTER_NULL_ON_FAILURE);
    $email = filter_var($v, FILTER_VALIDATE_EMAIL);
    $input = filter_input(INPUT_GET, 'id', FILTER_VALIDATE_INT);
    $unknown = filter_var($v, $filter);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$raw", "string|false"),
            ("$int", "int|false"),
            ("$positive", "int<1, max>|false"),
            ("$bounded", "int<1, 10>|false"),
            ("$float", "float|null"),
            ("$bool", "bool"),
            ("$nullableBool", "bool|null"),
            ("$email", "non-falsy-string|false"),
            ("$input", "int|false|null"),
            ("$unknown", "mixed"),
        ],
    );
}

/// `class_implements()` and its siblings only return `false` for a class
/// that cannot be loaded. An object's class always is, and a class-string's
/// failure is kept but not enforced.
#[test]
fn class_implements_drops_false_for_an_object() {
    let content = r#"<?php
class Widget {}
function probe(Widget $widget, string $name): void {
    $interfaces = class_implements($widget);
    $parents = class_parents($widget);
    $traits = class_uses($widget);
    $byName = class_implements($name);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$interfaces", "array<string, interface-string>"),
            ("$parents", "array<string, class-string>"),
            ("$traits", "array<string, trait-string>"),
            ("$byName", "array<string, interface-string>|false"),
        ],
    );
}

/// `get_defined_vars()` lists the variables in scope in the order PHP does,
/// first appearance in the source, and marks one some path never assigned
/// as optional. The global scope may hold anything an included file set.
#[test]
fn get_defined_vars_lists_the_variables_in_scope() {
    let content = r#"<?php
$top = get_defined_vars();
function probe(int $param, bool $flag): void {
    $local = 'foo';
    if ($flag) {
        $first = 1;
    } else {
        $second = 2;
    }
    $vars = get_defined_vars();
    $keys = array_keys(get_defined_vars());
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$top", "array<string, mixed>"),
            (
                "$vars",
                "array{param: int, flag: bool, local: 'foo', first?: 1, second?: 2}",
            ),
            (
                "$keys",
                "list<'param'|'flag'|'local'|'first'|'second'|'vars'>",
            ),
        ],
    );
}

/// Only a class that exists can have been declared, and phpredis hands back
/// the client itself or `false` from `pipeline()`, never `true`.
#[test]
fn declared_class_lists_and_redis_modes_are_typed_by_what_they_return() {
    let content = r#"<?php
function probe(Redis $redis): void {
    $classes = get_declared_classes();
    $interfaces = get_declared_interfaces();
    $traits = get_declared_traits();
    $pipeline = $redis->pipeline();
    $multi = $redis->multi();
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$classes", "list<class-string>"),
            ("$interfaces", "list<interface-string>"),
            ("$traits", "list<trait-string>"),
            ("$pipeline", "Redis|false"),
            ("$multi", "Redis|false"),
        ],
    );
}

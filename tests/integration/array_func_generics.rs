//! Integration tests for the array builtins that answer in terms of their
//! input's generics.
//!
//! phpstorm-stubs declare these as returning a bare `array`, an `int[]|string[]`
//! union, or `string|int|false`, because a signature without generics cannot
//! say "the key type of whatever you passed". Each test here pins one function
//! to the type its argument implies, and checks that an argument with nothing
//! to say (a bare `array`) still gets the declared type.
//!
//! The last test covers the binding machinery the rest of them rest on: which
//! alternative of a union `@param` a `@template` binds from.

use crate::common::{
    assert_assigned_types, collect_diagnostics_with, create_test_backend_with_full_stubs,
    message_text, type_at_marker,
};
use phpantom_lsp::Backend;

/// Assert the type of each assignment in `content`, keyed by the variable it
/// assigns to. Line numbers are found by scanning for `$name = `.
/// The key-reading builtins report the input's *key* type. The stubs spell
/// these out as `int[]|string[]` and `string|int|null`, which then fails
/// against a declared `array<string>` on the wrong branch.
#[test]
fn key_readers_report_the_input_key_type() {
    let content = r#"<?php
class User {}
/**
 * @param array<string, User> $byName
 * @param list<User> $users
 */
function probe(array $byName, array $users, array $bare): void {
    $names = array_keys($byName);
    $indices = array_keys($users);
    $first = array_key_first($byName);
    $last = array_key_last($byName);
    $cursor = key($byName);
    $unknown = array_keys($bare);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$names", "list<string>"),
            ("$indices", "list<int<0, max>>"),
            ("$first", "string|null"),
            ("$last", "string|null"),
            ("$cursor", "string|null"),
            // A bare `array` says nothing about its keys beyond PHP's own
            // rule that a key is an `array-key`.
            ("$unknown", "list<array-key>"),
        ],
    );
}

/// `array_search` hands back a *key*, so the `int` half of the stub's
/// `string|int|false` is impossible for a string-keyed array.
#[test]
fn array_search_reports_the_input_key_type() {
    let content = r#"<?php
/**
 * @param array<string, int> $byName
 * @param list<string> $names
 */
function probe(array $byName, array $names): void {
    $key = array_search(1, $byName);
    $index = array_search('a', $names);
}
"#;
    assert_assigned_types(
        content,
        &[("$key", "string|false"), ("$index", "int<0, max>|false")],
    );
}

/// `array_values` renumbers, so it keeps the element type and drops the key
/// type — it is a `list<V>`, never the `array<K, V>` it was handed.
#[test]
fn array_values_renumbers_to_a_list() {
    let content = r#"<?php
class User {}
/**
 * @param array<string, User> $byName
 * @param array<string, int> $counts
 */
function probe(array $byName, array $counts): void {
    $users = array_values($byName);
    $numbers = array_values($counts);
}
"#;
    assert_assigned_types(
        content,
        &[("$users", "list<User>"), ("$numbers", "list<int>")],
    );
}

/// The type-preserving family keeps its element type whether or not that
/// element is a scalar. A `list<string>` is as worth preserving as a
/// `list<User>`; both used to fall back to a bare `array`.
#[test]
fn preserving_builtins_keep_scalar_elements() {
    let content = r#"<?php
class User {}
/**
 * @param list<string> $names
 * @param list<User> $users
 */
function probe(array $names, array $users, array $bare): void {
    $unique = array_unique($names);
    $slice = array_slice($names, 0, 2);
    $merged = array_merge($names, $names);
    $reversed = array_reverse($names);
    $objects = array_reverse($users);
    $unknown = array_unique($bare);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$unique", "array<int<0, max>, string>"),
            ("$slice", "list<string>"),
            ("$merged", "list<string>"),
            ("$reversed", "list<string>"),
            ("$objects", "list<User>"),
            ("$unknown", "array"),
        ],
    );
}

/// The element-extracting family has the same scalar blind spot:
/// `array_pop(list<string>)` is a `string`, not `mixed`.  The `null` or
/// `false` an empty array gives stays alongside it.
#[test]
fn element_extractors_keep_scalar_elements() {
    let content = r#"<?php
class User {}
/**
 * @param list<string> $names
 * @param list<User> $users
 */
function probe(array $names, array $users): void {
    $popped = array_pop($names);
    $shifted = array_shift($names);
    $cursor = current($names);
    $object = array_pop($users);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$popped", "string|null"),
            ("$shifted", "string|null"),
            ("$cursor", "string|false"),
            ("$object", "User|null"),
        ],
    );
}

/// An element function hands back `null` or `false` when the array has no
/// entry to give, so the sentinel is dropped only for an array that is
/// provably non-empty.  `next()`, `prev()` and `array_find()` can miss on
/// any array, so they always keep it.
#[test]
fn element_extractors_add_the_sentinel_an_empty_array_gives() {
    let content = r#"<?php
class User {}
/**
 * @param list<User> $users
 * @param non-empty-list<User> $some
 */
function probe(array $users, array $some): void {
    $first = reset($users);
    $last = end($some);
    $popped = array_pop($some);
    $none = array_shift([]);
    $after = next($some);
    $found = array_find($some, fn (User $u) => true);
    $pieces = explode('/', 'a/b');
    $tail = end($pieces);
    $trimmed = explode('/', 'a/b', -1);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$first", "User|false"),
            ("$last", "User"),
            ("$popped", "User"),
            ("$none", "null"),
            ("$after", "User|false"),
            ("$found", "User|null"),
            ("$pieces", "non-empty-list<string>"),
            ("$tail", "string"),
            ("$trimmed", "list<string>"),
        ],
    );
}

/// `array_filter` with no callback keeps exactly the truthy members, so the
/// element type drops `null`. A callback the analysis cannot read leaves the
/// element type alone, since anything it approves of could be in there.
/// Either way the surviving entries keep their original keys, so a filtered
/// `list` comes back as `array<int<0, max>, T>`.
#[test]
fn array_filter_without_a_callback_drops_falsy_members() {
    let content = r#"<?php
class User {}
/**
 * @param array<string, string|null> $maybe
 * @param list<User|null> $users
 * @param list<string> $plain
 */
function probe(array $maybe, array $users, array $plain, callable $cb): void {
    $kept = array_filter($maybe);
    $present = array_filter($users);
    $chosen = array_filter($maybe, $cb);
    $truthy = array_filter($plain);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$kept", "array<string, non-falsy-string>"),
            ("$present", "array<int<0, max>, User>"),
            ("$chosen", "array<string, string|null>"),
            ("$truthy", "array<int<0, max>, non-falsy-string>"),
        ],
    );
}

/// `array_filter` keeps the key of every entry it keeps, so filtering a `list`
/// leaves gaps in the numbering and the result is no longer a `list`. The
/// renumbering functions around it are the ones that rebuild the promise, and
/// a filter may drop every entry, so a `non-empty-` refinement goes too, and
/// an array literal keeps its keys with each one made optional.
/// `array_unique` keeps the key of each first occurrence, which leaves gaps
/// the same way.
#[test]
fn array_filter_drops_the_list_promise_its_input_carried() {
    let content = r#"<?php
/**
 * @param list<int> $values
 * @param non-empty-list<int> $some
 * @param non-empty-array<string, int> $rows
 * @param array<string, int> $keyed
 */
function probe(array $values, array $some, array $rows, array $keyed, callable $cb): void {
    $filtered = array_filter($values, $cb);
    $truthy = array_filter($values);
    $from_non_empty = array_filter($some, $cb);
    $mapped = array_filter($rows, $cb);
    $unchanged = array_filter($keyed, $cb);
    $shape = array_filter([1, 2, 3], $cb);
    $renumbered = array_values(array_filter($values, $cb));
    $preserved = array_unique($values);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$filtered", "array<int<0, max>, int>"),
            ("$truthy", "array<int<0, max>, int>"),
            ("$from_non_empty", "array<int<0, max>, int>"),
            ("$mapped", "array<string, int>"),
            ("$unchanged", "array<string, int>"),
            ("$shape", "array{0?: 1, 1?: 2, 2?: 3}"),
            ("$renumbered", "list<int>"),
            ("$preserved", "array<int<0, max>, int>"),
        ],
    );
}

/// A `?bool` entry sitting alongside other nullable entries in the same
/// array shape must not stop `array_filter()` from stripping `null` off
/// its siblings: each entry's truthy half is worked out on its own, not
/// only when the whole merged value type happens to be a single nullable.
#[test]
fn array_filter_without_a_callback_strips_null_from_every_entry_sharing_a_bool() {
    let content = r#"<?php
function probe(?int $w, ?bool $a, ?string $s, ?DateTime $d): void {
    $arr = ['w' => $w, 'a' => $a, 's' => $s, 'd' => $d];
    $filtered = array_filter($arr);
}
"#;
    assert_assigned_types(
        content,
        &[(
            "$filtered",
            "array{w?: int, a?: true, s?: non-falsy-string, d?: DateTime}",
        )],
    );
}

/// `array_sum`/`array_product` are declared `int|float` for PHP's numeric
/// promotion, but an all-`int` array can only sum to an `int`. A union that
/// really can go either way keeps both.
#[test]
fn numeric_folds_narrow_on_an_all_int_array() {
    let content = r#"<?php
/**
 * @param array<int> $ints
 * @param list<float> $floats
 * @param list<int|float> $either
 * @param list<string> $strings
 */
function probe(array $ints, array $floats, array $either, array $strings, array $bare): void {
    $total = array_sum($ints);
    $product = array_product($ints);
    $money = array_sum($floats);
    $mixed = array_sum($either);
    $numeric = array_sum($strings);
    $unknown = array_sum($bare);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$total", "int"),
            ("$product", "int"),
            ("$money", "0|float"),
            ("$mixed", "int|float"),
            ("$numeric", "int|float"),
            ("$unknown", "int|float"),
        ],
    );
}

/// A builtin reached through the pipe operator is the call it stands for,
/// so the piped value decides its result as a written argument does.
#[test]
fn a_piped_builtin_reads_the_piped_value_like_a_written_argument() {
    let content = r#"<?php
/**
 * @param list<int> $ints
 * @param list<float> $floats
 */
function probe(array $ints, array $floats): void {
    $total = $ints |> array_sum(...);
    $chained = $ints |> array_values(...) |> array_sum(...);
    $money = $floats |> array_sum(...);
    $label = $ints |> label(...);
    $absolute = -5 |> abs(...);
    $number = '42' |> intval(...);
}

function label(array $values): string {
    return implode(',', $values);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$total", "int"),
            ("$chained", "int"),
            ("$money", "0|float"),
            // A function of the project's own still answers with what it declares.
            ("$label", "string"),
            ("$absolute", "5"),
            ("$number", "42"),
        ],
    );
}

/// A closure in a constant expression (PHP 8.5) is declared `Closure`, so
/// what it returns is read from the literal the constant holds.
#[test]
fn a_callback_held_by_a_class_constant_returns_what_its_literal_declares() {
    let content = r#"<?php
final class Item {
    public function __construct(public int $cents) {}
}

final class Totals {
    private const \Closure Cents = static function (Item $item): int {
        return $item->cents;
    };

    private const \Closure Label = static function (Item $item): string {
        return (string) $item->cents;
    };

    /** @param list<Item> $items */
    public function probe(array $items): void {
        $cents = array_map(self::Cents, $items);
        $labels = array_map(self::Label, $items);
        $total = array_sum(array_map(self::Cents, $items));
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$cents", "list<int>"),
            // The body narrows the `string` it declares, as `(string)` of an
            // int is a numeric string.
            (
                "$labels",
                "list<lowercase-string&numeric-string&uppercase-string>",
            ),
            ("$total", "int"),
        ],
    );
}

/// The closure's signature is read in the reader's file, so the classes it
/// names are the ones the declaring block imports, and `self` is the class
/// that declares the constant. A global `const` holding a closure is read
/// the same way.
#[test]
fn a_closure_constant_names_the_classes_its_declaring_block_imports() {
    let content = r#"<?php
namespace Lib\Models {
    final class Item {}
    final class Money { public function tag(): string { return ''; } }
}
namespace App {
    final class Money { public function tag(): int { return 1; } }
}
namespace App {
use Lib\Models\Item;
use Lib\Models\Money;

const TO_MONEY = static function (Item $item): Money { return new Money(); };

final class Totals {
    public const \Closure ToMoney = static function (Item $item): Money { return new Money(); };
    public const Inferred = static function (Item $item) { return new Money(); };
    public const \Closure ToSelf = static function (Item $item): self { return new self(); };
    public function tag(): float { return 1.0; }
}
}
namespace Other {
use App\Totals;
use Lib\Models\Item;
final class Money { public function tag(): bool { return true; } }
final class Reader {
    /** @param list<Item> $items */
    public function probe(array $items): void {
        $declared = array_map(Totals::ToMoney, $items)[0]->tag();
        $inferred = array_map(Totals::Inferred, $items)[0]->tag();
        $self = array_map(Totals::ToSelf, $items)[0]->tag();
        $global = array_map(\App\TO_MONEY, $items)[0]->tag();
    }
}
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$declared", "string"),
            ("$inferred", "string"),
            ("$self", "float"),
            ("$global", "string"),
        ],
    );
}

/// A `@template` named in more than one alternative of a union `@param`
/// binds from the alternative the argument's own shape matches, not from
/// whichever one happens to be written first.
#[test]
fn a_template_binds_through_a_union_param() {
    let content = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 */
class Collection {}

/**
 * @template TKey of array-key
 * @template TValue
 * @param Collection<TKey, TValue>|array<TKey, TValue> $items
 * @return array<TKey, TValue>
 */
function pick($items): array { return []; }

/**
 * @param array<string, int> $rows
 * @param list<string> $names
 */
function probe(array $rows, array $names): void {
    $picked = pick($rows);
    $listed = pick($names);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$picked", "array<string, int>"),
            ("$listed", "array<int<0, max>, string>"),
        ],
    );
}

/// `array_filter` in one of the two modes that hand the callback the key
/// keeps only the keys the callback approves of, so what its body asserts
/// about them describes the result's key type.
#[test]
fn array_filter_narrows_the_key_type_from_its_callback() {
    let content = r#"<?php
/**
 * @param array<string|int, string> $data
 */
function probe(array $data): void {
    $keyed = array_filter($data, fn (string|int $k): bool => is_string($k), ARRAY_FILTER_USE_KEY);
    $both = array_filter($data, fn (string $v, string|int $k): bool => is_string($k), ARRAY_FILTER_USE_BOTH);
    $closure = array_filter($data, function ($k) { return is_int($k); }, ARRAY_FILTER_USE_KEY);
    $negated = array_filter($data, fn ($k) => !is_int($k), ARRAY_FILTER_USE_KEY);
    $conjunction = array_filter($data, fn ($k) => is_string($k) && $k !== '', ARRAY_FILTER_USE_KEY);
    $named = array_filter($data, 'is_string', ARRAY_FILTER_USE_KEY);
    $inline = array_keys(array_filter($data, fn ($k) => is_string($k), ARRAY_FILTER_USE_KEY));
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$keyed", "array<string, string>"),
            ("$both", "array<string, string>"),
            ("$closure", "array<int, string>"),
            ("$negated", "array<string, string>"),
            ("$conjunction", "array<non-empty-string, string>"),
            ("$named", "array<string, string>"),
            ("$inline", "list<string>"),
        ],
    );
}

/// In the two modes that hand the callback the value, what its body asserts
/// about it describes the result's element type — the whole point of
/// `array_filter($items, fn ($i) => $i !== null)`.
#[test]
fn array_filter_narrows_the_element_type_from_its_callback() {
    let content = r#"<?php
class User {}
class Admin extends User {}
/**
 * @param array<string, string|null> $maybe
 * @param list<User|Admin> $users
 * @param array<int|string> $mixed
 */
function probe(array $maybe, array $users, array $mixed): void {
    $present = array_filter($maybe, fn ($v) => $v !== null);
    $guarded = array_filter($maybe, fn ($v) => !is_null($v));
    $named = array_filter($mixed, 'is_int');
    $closure = array_filter($mixed, function ($v) { return is_string($v); });
    $instances = array_filter($users, fn ($v) => $v instanceof Admin);
    $both = array_filter($maybe, fn ($v, $k) => $v !== null, ARRAY_FILTER_USE_BOTH);
    $inline = array_values(array_filter($maybe, fn ($v) => $v !== null));
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$present", "array<string, string>"),
            ("$guarded", "array<string, string>"),
            ("$named", "array<int>"),
            ("$closure", "array<string>"),
            ("$instances", "array<int<0, max>, Admin>"),
            ("$both", "array<string, string>"),
            ("$inline", "list<string>"),
        ],
    );
}

/// `get_class($v) !== Foo::class` is not `!($v instanceof Foo)`: it rules out
/// exactly one class, so a subclass, whose `get_class()` names the subclass,
/// passes the comparison and survives the filter.
#[test]
fn array_filter_keeps_subclasses_past_a_negated_exact_class_check() {
    let content = r#"<?php
class Animal {}
class Dog extends Animal {}
class Puppy extends Dog {}
final class Cat extends Animal {}
/**
 * @param list<Dog|Puppy|Cat> $pets
 */
function probe(array $pets): void {
    $not_exactly_a_dog = array_filter($pets, fn ($v) => get_class($v) !== Dog::class);
    $not_exactly_a_cat = array_filter($pets, fn ($v) => get_class($v) !== Cat::class);
    $not_a_dog_at_all = array_filter($pets, fn ($v) => !($v instanceof Dog));
    $exactly_a_dog = array_filter($pets, fn ($v) => get_class($v) === Dog::class);
}
"#;
    // A `Dog` that is not exactly a `Dog` is one of its subclasses, which
    // can be one the list does not name; only a final class is ruled out.
    assert_assigned_types(
        content,
        &[
            ("$not_exactly_a_dog", "array<int<0, max>, Dog|Puppy|Cat>"),
            ("$not_exactly_a_cat", "array<int<0, max>, Dog|Puppy>"),
            ("$not_a_dog_at_all", "array<int<0, max>, Cat>"),
            ("$exactly_a_dog", "array<int<0, max>, Dog>"),
        ],
    );
}

/// An `instanceof` check on a union member that already names the checked
/// class keeps that member as it was written, type arguments included — the
/// member is the more specific of the two, so replacing it with the bare
/// class would throw away what the chain after the filter needs.
#[test]
fn array_filter_keeps_the_type_arguments_of_a_narrowed_union_member() {
    let content = r#"<?php
class User {}
/**
 * @template T
 */
class Collection {
    /** @return T */
    public function first() {}
}
/**
 * @param list<Collection<User>|string> $items
 */
function probe(array $items): void {
    $collections = array_filter($items, fn ($v) => $v instanceof Collection);
}
"#;
    assert_assigned_types(
        content,
        &[("$collections", "array<int<0, max>, Collection<User>>")],
    );
}

/// Only the strict comparison proves a value is null. `!($v != null)` is the
/// loose `$v == null` spelled backwards, and that also admits `''`, `0` and
/// `[]`, so it narrows nothing.
#[test]
fn array_filter_does_not_read_a_negated_loose_null_check_as_a_strict_one() {
    let content = r#"<?php
/**
 * @param list<string|null> $xs
 */
function probe(array $xs): void {
    $loose = array_filter($xs, fn ($v) => !($v != null));
    $strict = array_filter($xs, fn ($v) => !($v !== null));
    $present = array_filter($xs, fn ($v) => !($v === null));
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$loose", "array<int<0, max>, string|null>"),
            ("$strict", "array<int<0, max>, null>"),
            ("$present", "array<int<0, max>, string>"),
        ],
    );
}

/// A callback handed only the key says nothing about the values, and a
/// callback that admits every value it could receive leaves the element type
/// as it found it.
#[test]
fn array_filter_keeps_the_element_type_a_callback_says_nothing_about() {
    let content = r#"<?php
/**
 * @param array<string, string|null> $maybe
 */
function probe(array $maybe, callable $cb): void {
    $key_mode = array_filter($maybe, fn ($k) => is_string($k), ARRAY_FILTER_USE_KEY);
    $opaque = array_filter($maybe, $cb);
    $unrelated = array_filter($maybe, fn ($v) => strlen((string) $v) > 2);
    $every = array_filter($maybe, fn ($v) => is_string($v) || is_null($v));
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$key_mode", "array<string, string|null>"),
            ("$opaque", "array<string, string|null>"),
            ("$unrelated", "array<string, string|null>"),
            ("$every", "array<string, string|null>"),
        ],
    );
}

/// A callback that proves nothing about the key it is handed leaves the
/// key type alone, and so does one whose key never reaches it.
#[test]
fn array_filter_keeps_the_key_type_a_callback_says_nothing_about() {
    let content = r#"<?php
/**
 * @param array<string|int, string> $data
 */
function probe(array $data): void {
    $plain = array_filter($data, fn (string $v): bool => $v !== '');
    $value_mode = array_filter($data, fn (string $v): bool => is_string($v));
    $unrelated = array_filter($data, fn ($k) => strlen((string) $k) > 2, ARRAY_FILTER_USE_KEY);
    $either = array_filter($data, fn ($v, $k) => is_int($k) || is_string($k), ARRAY_FILTER_USE_BOTH);
    $branching = array_filter($data, function ($k) { if ($k === 0) { return true; } return is_string($k); }, ARRAY_FILTER_USE_KEY);
}
"#;
    assert_assigned_types(
        content,
        &[
            // The value it rules `''` out of narrows; the key stays.
            ("$plain", "array<string|int, non-empty-string>"),
            ("$value_mode", "array<string|int, string>"),
            ("$unrelated", "array<string|int, string>"),
            ("$either", "array<string|int, string>"),
            ("$branching", "array<string|int, string>"),
        ],
    );
}

/// `array<T>` and `T[]` name a value type and leave the key domain open, so
/// the callback narrows every key PHP permits — the same result the spelled
/// out `array<string|int, T>` gets. A `list<T>` does promise `int` keys, so
/// a callback asking for string keys has nothing to keep and the result is
/// `array{}`.
#[test]
fn array_filter_narrows_the_open_key_domain_of_a_shorthand_array() {
    let content = r#"<?php
/**
 * @param array<string> $shorthand
 * @param string[] $slice
 * @param list<string> $sequential
 */
function probe(array $shorthand, array $slice, array $sequential): void {
    $from_shorthand = array_filter($shorthand, fn ($k) => is_string($k), ARRAY_FILTER_USE_KEY);
    $from_slice = array_filter($slice, fn ($k) => is_string($k), ARRAY_FILTER_USE_KEY);
    $from_list = array_filter($sequential, fn ($k) => is_string($k), ARRAY_FILTER_USE_KEY);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$from_shorthand", "array<string, string>"),
            ("$from_slice", "array<string, string>"),
            ("$from_list", "array{}"),
        ],
    );
}

/// A narrowed key type survives PHP's array union: `+` combines what each
/// operand actually carries, so merging two string-keyed arrays stays
/// string-keyed however the operands were spelled.
#[test]
fn the_array_union_operator_keeps_a_narrowed_key_type() {
    let content = r#"<?php
/**
 * @param array<string> $raw
 * @return array<string, string>
 */
function shared(array $raw): array { return []; }

/**
 * @param array<string> $raw
 */
function probe(array $raw): void {
    $narrowed = array_filter($raw, fn ($k) => is_string($k), ARRAY_FILTER_USE_KEY);
    $left = shared($raw) + $narrowed;
    $right = $narrowed + shared($raw);
    $chained = shared($raw) + $narrowed + shared($raw);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$narrowed", "array<string, string>"),
            ("$left", "array<string, string>"),
            ("$right", "array<string, string>"),
            ("$chained", "array<string, string>"),
        ],
    );
}

/// A method call handed straight to a key-reading builtin binds the same
/// key type a local holding its result would. The forward walker seeds a
/// subject key for the call before it can answer it, and that empty entry
/// used to be read as `mixed` — an answer wide enough to stop the argument
/// ever reaching the call resolver that knows its return type.
#[test]
fn a_key_reader_binds_from_a_method_call_argument() {
    let content = r#"<?php
class Registry {
    /** @return array<string, string> */
    public function templates(): array { return []; }

    /** @return array<int, string> */
    public function rows(): array { return []; }
}

function probe(Registry $registry): void {
    $names = array_keys($registry->templates());
    $indices = array_keys($registry->rows());
    $values = array_values($registry->templates());
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$names", "list<string>"),
            ("$indices", "list<int>"),
            ("$values", "list<string>"),
        ],
    );
}

/// An index PHP only produces by computing it (`$m[$line + 1]`) types the
/// written element just as a plain variable index does. Resolving it
/// through the narrower expression resolver left arithmetic unanswered and
/// widened the whole key domain to `array-key`.
#[test]
fn a_computed_index_keeps_the_key_type_it_computes() {
    let content = r#"<?php
function probe(string $contents, int $start): void {
    $lines = [];
    foreach (explode("\n", $contents) as $index => $line) {
        $lines[$index + 1] = $line;
    }
    $offsets = $lines;

    $pairs = [];
    $pairs[$start] = 'a';
    $pairs[$start + 1] = 'b';
    $doubled = $pairs;

    $cursor = $start;
    $seen = [];
    $seen[++$cursor] = 'c';
    $counted = $seen;
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$offsets", "non-empty-array<int<1, max>, string>"),
            ("$doubled", "non-empty-array<int, 'a'|'b'>"),
            ("$counted", "non-empty-array<int, 'c'>"),
        ],
    );
}

/// The array-function rules are keyed on the bare function name, but a call
/// written `\array_sum($x)` reaches them spelled with the leading namespace
/// separator. Writing the separator used to disable every one of them.
#[test]
fn a_fully_qualified_call_still_gets_the_array_rules() {
    let content = r#"<?php
class User {}
/**
 * @param list<int> $counts
 * @param list<User> $users
 */
function probe(array $counts, array $users): void {
    $total = \array_sum($counts);
    $last = \array_pop($users);
    $kept = \array_filter($users);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$total", "int"),
            ("$last", "User|null"),
            ("$kept", "array<int<0, max>, User>"),
        ],
    );
}

/// `array_chunk()` is the one splitter that adds a level of nesting rather
/// than rearranging entries, so its elements are arrays of the input's
/// elements. Grouping it with the type-preserving functions handed back the
/// input's element type and reported each chunk as a single entry.
#[test]
fn array_chunk_nests_the_elements_it_groups() {
    let content = r#"<?php
/**
 * @param array<int, string> $ids
 * @param array<string, int> $byName
 * @param list<string> $names
 */
function probe(array $ids, array $byName, array $names): void {
    $batches = array_chunk($ids, 500);
    $keyed = array_chunk($byName, 10, true);
    $renumbered = array_chunk($byName, 10, false);
    $positioned = array_chunk($names, 10, true);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$batches", "list<non-empty-list<string>>"),
            ("$keyed", "list<non-empty-array<string, int>>"),
            ("$renumbered", "list<non-empty-list<int>>"),
            ("$positioned", "list<non-empty-array<int<0, max>, string>>"),
        ],
    );
}

/// `array_key_first`/`array_key_last`/`key` are stubbed `TKey|null` because
/// an empty array has no key to report. An argument that proves it has
/// entries rules the `null` out; one that does not keeps it.
#[test]
fn the_key_readers_drop_null_for_a_non_empty_array() {
    let content = r#"<?php
/**
 * @param array<int, float> $weights
 * @param non-empty-array<string, int> $tallies
 */
function probe(array $weights, array $tallies): void {
    $maybe = array_key_last($weights);
    assert($weights !== []);
    $proven = array_key_last($weights);
    $declared = array_key_first($tallies);
    $current = key($tallies);
    $literal = array_key_first(['a' => 1, 'b' => 2]);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$maybe", "int|null"),
            ("$proven", "int"),
            ("$declared", "string"),
            ("$current", "string"),
            ("$literal", "'a'"),
        ],
    );
}

/// `array_map()` resolves its element type from the callback's return, which
/// used to mean an inline closure only. A callable string names a function
/// whose declared return says the same thing, and either way the single-array
/// form keeps the input's keys instead of renumbering them into a list.
#[test]
fn array_map_reads_a_named_callback_and_keeps_the_input_keys() {
    let content = r#"<?php
/**
 * @param array<int, string> $rows
 * @param array<string, string> $byName
 * @param list<string> $lines
 */
function probe(array $rows, array $byName, array $lines): void {
    $named = array_map('intval', $rows);
    $inline = array_map(fn (string $s): int => (int) $s, $rows);
    $keyed = array_map('intval', $byName);
    $sequential = array_map('intval', $lines);
    $zipped = array_map('str_repeat', $lines, $lines);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$named", "array<int, int>"),
            ("$inline", "array<int, int>"),
            ("$keyed", "array<string, int>"),
            ("$sequential", "list<int>"),
            ("$zipped", "list<string>"),
        ],
    );
}

/// A callback parameter is bound from one element of the array it is handed,
/// including when the argument is a union of array shapes: a `@template`
/// that cannot read an element out of a container binds nothing rather than
/// binding the container itself.
#[test]
fn a_callback_parameter_binds_an_element_of_a_shape_union() {
    let content = r#"<?php
class Lexer {
    public function getLabel(int $token): string { return ''; }
}
class RichParser {
    private const TOKEN_A = 3;
    private const TOKEN_B = 2;
    private Lexer $lexer;

    /** @param array<string, Lexer> $opaque */
    public function probe(bool $cond, array $opaque): void
    {
        $expected = $cond ? [self::TOKEN_A] : [self::TOKEN_A, self::TOKEN_B];
        array_map(fn ($token) => $this->lexer->getLabel(/*TOKEN*/$token), $expected);
        array_map(fn ($lexer) => /*OPAQUE*/$lexer, $opaque);
    }
}
"#;
    let backend = create_test_backend_with_full_stubs();
    let uri = "file:///array_func_generics_shape_union.php";
    backend.update_ast(uri, content);
    // Both arms are literal, so the element type is the values themselves
    // rather than the `int` they widen to.
    assert_eq!(type_at_marker(&backend, uri, content, "TOKEN"), "3|2");
    assert_eq!(type_at_marker(&backend, uri, content, "OPAQUE"), "Lexer");
}

/// `array_merge` concatenates its arguments rather than rearranging one of
/// them, so every argument contributes to the element type. Reading only the
/// first is what left the accumulator idiom (`$out = []; … $out =
/// array_merge($out, $more);`) permanently typed as the empty array it
/// started as, which cost every read off it — `$out[$i]->m()` included — its
/// type.
#[test]
fn array_merge_unions_every_argument() {
    let content = r#"<?php
class User {}
class Order {}
/**
 * @param list<User> $users
 * @param list<Order> $orders
 * @param array<string, User> $byName
 */
function probe(array $users, array $orders, array $byName): void {
    $seeded = array_merge([], $users);
    $both = array_merge($users, $orders);
    $three = array_merge($users, $orders, $byName);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$seeded", "list<User>"),
            ("$both", "list<User|Order>"),
            ("$three", "array<int<0, max>|string, User|Order>"),
        ],
    );
}

/// The keys follow PHP's own two rules: an integer key is renumbered as the
/// entry is appended, a string key is carried over. So an all-integer merge
/// is a `list`, an all-string one keeps its `string` keys, and a mix carries
/// both.
///
/// An argument that names only its value type (`array<T>`, `T[]`) promises
/// nothing about its keys, and the result says just as little.
#[test]
fn array_merge_keys_follow_php_renumbering() {
    let content = r#"<?php
class User {}
class Order {}
/**
 * @param list<User> $users
 * @param array<string, User> $byName
 * @param array<string, Order> $ordersByName
 * @param array<User> $loose
 * @param User[] $shorthand
 */
function probe(array $users, array $byName, array $ordersByName, array $loose, array $shorthand): void {
    $strings = array_merge($byName, $ordersByName);
    $mixed = array_merge($users, $byName);
    $open = array_merge($loose, $users);
    $shorthandOpen = array_merge($shorthand, $byName);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$strings", "array<string, User|Order>"),
            ("$mixed", "array<int<0, max>|string, User>"),
            ("$open", "array<User>"),
            ("$shorthandOpen", "array<User>"),
        ],
    );
}

/// An argument the rule cannot read could contribute anything, so it declines
/// and leaves the stub's bare `array` standing rather than claim a union that
/// is missing a member. A bare `array` names no element type. A spread holds
/// the arrays to merge, so it contributes what one of its elements would. Two
/// empty literals are shapes it can read, and merge to the empty shape.
#[test]
fn array_merge_declines_on_arguments_it_cannot_read() {
    let content = r#"<?php
class User {}
/**
 * @param list<User> $users
 * @param list<list<User>> $groups
 */
function probe(array $users, array $groups, array $bare): void {
    $withBare = array_merge($users, $bare);
    $spread = array_merge(...$groups);
    $empty = array_merge([], []);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$withBare", "array"),
            ("$spread", "list<User>"),
            ("$empty", "array{}"),
        ],
    );
}

/// Merging shapes keeps their entries: a later string key overwrites an
/// earlier one in place (joining both values when it is optional), and
/// integer keys are renumbered in the order they are appended.
#[test]
fn array_merge_of_shapes_keeps_their_entries() {
    let content = r#"<?php
/**
 * @param array{id: int, name: string} $row
 * @param array{name?: null} $patch
 */
function probe(array $row, array $patch): void {
    $renumbered = array_merge(['a' => 1, 5 => 'x'], [7 => 'y']);
    $patched = array_merge($row, $patch);
    $overwritten = array_merge($row, ['id' => 'new']);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$renumbered", "array{a: 1, 0: 'x', 1: 'y'}"),
            ("$patched", "array{id: int, name: string|null}"),
            ("$overwritten", "array{id: 'new', name: string}"),
        ],
    );
}

/// A callback held in a variable as one of several type-check names keeps
/// whatever any of them accepts.
#[test]
fn array_filter_with_a_callable_string_variable_narrows_by_each_alternative() {
    let content = r#"<?php
/** @param array<string, int|string|float|null> $map */
function probe(array $map, bool $flag): void {
    $single = 'is_string';
    $either = $flag ? 'is_string' : 'is_int';
    $strings = array_filter($map, $single);
    $scalars = array_filter($map, $either);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$strings", "array<string, string>"),
            ("$scalars", "array<string, string|int>"),
        ],
    );
}

/// A first-class callable hands `array_map` the method or function itself,
/// so its declared return is what each element becomes. Without it the
/// element passed straight through, and `array_map(Row::fromCache(...),
/// $rows)` read back as the rows it was built from.
#[test]
fn array_map_with_a_first_class_callable_returns_what_the_callable_returns() {
    let content = r#"<?php
class Row {
    /** @param array{id: int} $data */
    public static function fromCache(array $data): self { return new self(); }
}
/**
 * @param list<array{id: int}> $rows
 * @param list<Stringable> $labels
 */
function probe(array $rows, array $labels): void {
    $objects = array_map(Row::fromCache(...), $rows);
    $texts = array_map(strval(...), $labels);
}
"#;
    assert_assigned_types(
        content,
        &[("$objects", "list<Row>"), ("$texts", "list<string>")],
    );
}

/// Flipping a shape swaps each key with its value, so the pairing survives,
/// and a union of shapes flips each alternative. A repeated value keeps the
/// last key holding it, which a PHPDoc shape, whose keys may come in any
/// order, leaves open.
#[test]
fn array_flip_of_shapes_pairs_each_value_with_its_key() {
    let content = r#"<?php
/**
 * @param array{X: 'x', Y: 'y'}|array{Z: 'z'} $aliases
 * @param array{a: 1, b?: '2'} $optional
 * @param array{a: 1, b: 1} $repeated
 */
function probe(array $aliases, array $optional, array $repeated): void {
    $byAlias = array_flip($aliases);
    $byNumber = array_flip($optional);
    $literal = array_flip(['1', '2']);
    $collapsed = array_flip($repeated);
    $lastWins = array_flip(['a' => 1, 'b' => 2, 'c' => 1]);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$byAlias", "array{x: 'X', y: 'Y'}|array{z: 'Z'}"),
            ("$byNumber", "array{1: 'a', 2?: 'b'}"),
            ("$literal", "array{1: 0, 2: 1}"),
            ("$collapsed", "array{1: 'a'|'b'}"),
            ("$lastWins", "array{1: 'c', 2: 'b'}"),
        ],
    );
}

/// A callback whose type names what it calls gives what that call returns,
/// not the element it was handed, with the arguments binding the callee's
/// own templates.
#[test]
fn array_map_calls_the_function_or_method_a_callable_value_names() {
    let content = r#"<?php
class Item {}
class Other {}
class Maker {
    public function item(Other $o): Item { return new Item(); }
    public static function make(Other $o): Item { return new Item(); }
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public function same($value) { return $value; }
    public function __invoke(Other $o): Item { return new Item(); }
}
function make_item(Other $o): Item { return new Item(); }
/** @param list<Other> $others */
function probe(Maker $maker, array $others, bool $flag): void {
    $pair = [$maker, 'item'];
    $static = [Maker::class, 'make'];
    $generic = [$maker, 'same'];
    $function = 'make_item';
    $method = 'Maker::make';
    $either = $flag ? [$maker, 'item'] : fn (Other $o): Other => $o;
    $fromPair = array_map($pair, $others);
    $fromNew = array_map([new Maker(), 'item'], $others);
    $fromStatic = array_map($static, $others);
    $fromGeneric = array_map($generic, $others);
    $fromFunction = array_map($function, $others);
    $fromMethod = array_map($method, $others);
    $fromInvokable = array_map($maker, $others);
    $fromEither = array_map($either, $others);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$fromPair", "list<Item>"),
            ("$fromNew", "list<Item>"),
            ("$fromStatic", "list<Item>"),
            ("$fromGeneric", "list<Other>"),
            ("$fromFunction", "list<Item>"),
            ("$fromMethod", "list<Item>"),
            ("$fromInvokable", "list<Item>"),
            ("$fromEither", "list<Item|Other>"),
        ],
    );
}

/// Calling such a value directly is the same call, however its arguments
/// are passed: they bind the callee's templates and decide its conditional
/// return.
#[test]
fn calling_a_value_that_names_its_callee_binds_from_the_arguments() {
    let content = r#"<?php
class Item {}
class Other {}
class Maker {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public function same($value) { return $value; }
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public static function make($value) { return $value; }
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public function second(int $n, $value) { return $value; }
    /** @return ($full is true ? Item : Other) */
    public function pick(int $n = 0, bool $full = false) { return new Item(); }
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public function __invoke($value) { return $value; }
}
/**
 * @template T
 * @param T $value
 * @return T
 */
function same($value) { return $value; }
/**
 * @template T
 * @template R
 * @param T $value
 * @param callable(T): R $callback
 * @return R
 */
function apply($value, callable $callback) { return $callback($value); }
/** @param array{int, Item} $pair */
function probe(Maker $maker, array $pair): void {
    $callback = [$maker, 'same'];
    $static = [Maker::class, 'make'];
    $method = 'Maker::make';
    $function = 'same';
    $second = [$maker, 'second'];
    $pick = [$maker, 'pick'];

    $fromArray = $callback(new Item());
    $fromStatic = $static(new Item());
    $fromMethod = $method(new Item());
    $fromFunction = $function(new Item());
    $fromInvokable = $maker(new Item());
    $fromPipe = new Item() |> $callback;
    $fromLiteral = ([$maker, 'same'])(new Item());
    $nested = $callback($callback(new Item()));
    $named = $second(value: new Item(), n: 1);
    $unpacked = $second(...$pair);
    $picked = $pick(full: true);
    $unpicked = $pick();
    $forwarded = call_user_func($callback, new Item());
    $forwardedArray = call_user_func_array($callback, [new Item()]);
    $applied = apply(new Item(), $callback);
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$fromArray", "Item"),
            ("$fromStatic", "Item"),
            ("$fromMethod", "Item"),
            ("$fromFunction", "Item"),
            ("$fromInvokable", "Item"),
            ("$fromPipe", "Item"),
            ("$fromLiteral", "Item"),
            ("$nested", "Item"),
            ("$named", "Item"),
            ("$unpacked", "Item"),
            ("$picked", "Item"),
            ("$unpicked", "Other"),
            ("$forwarded", "Item"),
            ("$forwardedArray", "Item"),
            ("$applied", "Item"),
        ],
    );
}

/// The same holds when a member is read straight off the call.
#[test]
fn a_member_of_what_a_callable_value_returns_is_checked_on_the_bound_class() {
    let php = r#"<?php
class Item {}
class Other {}
class Maker {
    /**
     * @template T
     * @param T $value
     * @return T
     */
    public function same(int $n, $value) { return $value; }
    public function item(): Item { return new Item(); }
}
function probe(Maker $maker, bool $flag): void {
    $callback = [$maker, 'same'];
    $callback(1, new Item())->first();
    $callback(value: new Item(), n: 1)->second();
    ([$maker, 'same'])(1, new Item())->third();
    call_user_func($callback, 1, new Item())->fourth();
    call_user_func_array($callback, [1, new Item()])->fifth();
    \Closure::fromCallable($callback)(1, new Item())->sixth();
    $either = $flag ? [$maker, 'item'] : [$maker, 'same'];
    $either(1, new Other())->seventh();
    $assigned = $either(1, new Other());
    $assigned->eighth();
}
"#;
    let diagnostics = collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        php,
        Backend::collect_unknown_member_diagnostics,
    );
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(|d| message_text(&d.message))
        .collect();
    assert_eq!(
        messages,
        [
            "Method Item::first() not found",
            "Method Item::second() not found",
            "Method Item::third() not found",
            "Method Item::fourth() not found",
            "Method Item::fifth() not found",
            "Method Item::sixth() not found",
            "Method seventh() not found on any of Item, Other",
            "Method eighth() not found on any of Item, Other",
        ]
    );
}

const REBOUND_CLOSURE_CLASSES: &str = r#"<?php
class Item {}
class Other {}
class Bound {
    public Item $prop;
    public function item(int $i): Item { return new Item(); }
}
class Host {
    /** @param-closure-this Bound $callback */
    public static function bind(callable $callback): void {}
}
class Provider {
    public Other $prop;
    public function __call(string $name, array $args): Other { return new Other(); }
"#;

/// A callback written in a closure that a call binds to another object reads
/// that object as `$this`, not the class around the closure.
#[test]
fn array_map_callback_in_a_rebound_closure_reads_the_bound_this() {
    let content = format!(
        "{REBOUND_CLOSURE_CLASSES}{}",
        r#"    public function boot(): void {
        $outside = array_map(fn ($i) => $this->item($i), [1]);
        Host::bind(function () {
            $array = array_map([$this, 'item'], [1]);
            $arrow = array_map(fn ($i) => $this->item($i), [1]);
            $closure = array_map(function ($i) { return $this->item($i); }, [1]);
            $firstClass = array_map($this->item(...), [1]);
            $property = array_map(fn ($i) => $this->prop, [1]);
            $self = array_map(fn ($i) => $this, [1]);
            $nested = array_map(fn ($i) => array_map(fn ($j) => $this->item($j), [1]), [1]);
            $element = $arrow[0];
            $inline = array_map(fn ($i) => $this->item($i), [1])[0];
        });
    }
}
"#
    );
    assert_assigned_types(
        &content,
        &[
            ("$outside", "array{Other}"),
            ("$array", "array{Item}"),
            ("$arrow", "array{Item}"),
            ("$closure", "array{Item}"),
            ("$firstClass", "array{Item}"),
            ("$property", "array{Item}"),
            ("$self", "array{Bound}"),
            ("$nested", "array{array{Item}}"),
            ("$element", "Item"),
            ("$inline", "Item"),
        ],
    );
}

/// The same holds when a member is read off an element of the result.
#[test]
fn a_member_of_what_a_callback_in_a_rebound_closure_returns_is_checked_on_its_class() {
    let php = format!(
        "{REBOUND_CLOSURE_CLASSES}{}",
        r#"    public function boot(): void {
        Host::bind(function () {
            $a = array_map([$this, 'item'], [1]);
            $b = array_map(fn ($i) => $this->item($i), [1]);
            $a[0]->first();
            $b[0]->second();
            foreach ($a as $x) { $x->third(); }
            foreach ($b as $y) { $y->fourth(); }
            foreach (array_map(fn ($i) => $this->item($i), [1]) as $z) { $z->fifth(); }
            [$p] = $b;
            $p->sixth();
        });
    }
}
"#
    );
    let diagnostics = collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        &php,
        Backend::collect_unknown_member_diagnostics,
    );
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(|d| message_text(&d.message))
        .collect();
    assert_eq!(
        messages,
        [
            "Method Item::first() not found",
            "Method Item::second() not found",
            "Method Item::third() not found",
            "Method Item::fourth() not found",
            "Method Item::fifth() not found",
            "Method Item::sixth() not found",
        ]
    );
}

/// An arrow function captures the variables around it, except those its own
/// parameters hide.
#[test]
fn array_map_arrow_function_reads_the_variables_around_it() {
    let content = r#"<?php
class Item {}
class Other { public ?Item $prop; }
class Holder { public ?Other $prop; }
/** @param list<Holder> $holders */
function probe(Item $item, Other $holder, array $holders): void {
    $captured = array_map(fn ($i) => $item, [1]);
    $hidden = array_map(fn ($item) => $item, [1]);
    if ($holder->prop !== null) {
        $path = array_map(fn ($i) => $holder->prop, [1]);
        $hiddenPath = array_map(fn ($holder) => $holder->prop, $holders);
    }
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$captured", "array{Item}"),
            ("$hidden", "array{1}"),
            ("$path", "array{Item}"),
            ("$hiddenPath", "list<?Other>"),
        ],
    );
}

/// The declarations the array literal argument tests below call.
const KEYED_TEMPLATE_FUNCTIONS: &str = r#"<?php
/**
 * @template TKey of array-key
 * @template TValue
 * @param array<TKey, TValue> $array
 * @param callable(TValue, TKey): bool $callback
 * @return array<TKey, TValue>
 */
function reject(array $array, callable $callback): array { return $array; }
/** @return array<string, string> */
function headers(): array { return []; }
function wantsInt(int $i): void {}
"#;

/// `array<TKey, TValue>` handed an array literal binds from every element,
/// a spread giving the keys and values it copies, so the literal is accepted.
#[test]
fn array_literal_argument_binds_key_and_value_from_every_element() {
    let content = format!(
        "{KEYED_TEMPLATE_FUNCTIONS}{}",
        r#"
/**
 * @param array<int, float> $floats
 * @param list<string> $list
 * @param ArrayIterator<string, float> $iterator
 */
function probe(array $floats, array $list, ArrayIterator $iterator, array $bare): void {
    $any = fn($value, $key) => true;
    $spread = reject([...headers()], $any);
    $longSyntax = reject(array(...headers()), $any);
    $spreadList = reject([...$list], $any);
    $twoSpreads = reject([...headers(), ...$floats], $any);
    $besideValue = reject([1, ...headers()], $any);
    $spreadObject = reject([...$iterator], $any);
    $spreadShape = reject([...['q' => 1, 2]], $any);
    $spreadUnknown = reject([...$bare], $any);
    $mixedKeys = reject(['a' => 1, 5 => 2.5], $any);
    $numericKey = reject(['5' => 1], $any);
}
"#
    );
    assert_assigned_types(
        &content,
        &[
            ("$spread", "array<string, string>"),
            ("$longSyntax", "array<string, string>"),
            ("$spreadList", "array<int, string>"),
            ("$twoSpreads", "array<string|int, string|float>"),
            ("$besideValue", "array<int|string, 1|string>"),
            ("$spreadObject", "array<string, float>"),
            ("$spreadShape", "array<string|int, 1|2>"),
            ("$spreadUnknown", "array<array-key, mixed>"),
            ("$mixedKeys", "array<string|int, 1|float>"),
            ("$numericKey", "array<int, 1>"),
        ],
    );
}

#[test]
fn array_literal_argument_with_a_spread_is_not_a_mismatch() {
    let content = format!(
        "{KEYED_TEMPLATE_FUNCTIONS}{}",
        r#"
reject([...headers()], fn($value, $key) => str_starts_with($key, 'HTTP_'));
reject([1, 'x' => 2, ...headers()], fn($value, $key) => true);
wantsInt(reject([...headers()], fn($value, $key) => true));
"#
    );
    let diagnostics = collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        &content,
        Backend::collect_argument_type_diagnostics,
    );
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(|d| message_text(&d.message))
        .collect();
    assert_eq!(
        messages,
        ["Argument 1 ($i) expects int, got array<string, string>"]
    );
}

/// A key the spread array may lack keeps its own type: the result holds what
/// was there before or what the spread sets, never another key's value.
#[test]
fn spread_of_optional_string_keys_keeps_each_key_with_its_type() {
    let content = r#"<?php
/**
 * @param array{scheme: string, query: array<string>} $base
 * @param array{scheme?: string, query?: array<string>} $parts
 * @param array{a?: int, b?: string, c?: bool, d?: float, e?: null, f?: object} $many
 * @param array{a?: string} $maybe
 * @param array<string, int> $map
 * @param array{a?: string, ...<string, int>} $unsealed
 * @param array{a: int}|array{b: string} $either
 * @param array{0?: int, name?: string} $mixed
 * @param list<int> $list
 * @param 'a'|'b' $key
 */
function probe(array $base, array $parts, array $many, array $maybe, array $map, array $unsealed, array $either, array $mixed, array $list, string $key): void {
    $overridden = [...$base, ...$parts];
    $wide = [...$many];
    $added = ['z' => 1, ...$maybe];
    $eitherValue = ['a' => 1, ...$maybe];
    $afterMap = [...$map, ...$maybe];
    $copied = [...$unsealed];
    $overUnsealed = ['a' => true, ...$unsealed];
    $written = [...$maybe, 'a' => 1];
    $union = [...$either];
    $shifted = [...$mixed, true];
    $oneOf = ['a' => true, ...$list, $key => 's'];
}
"#;
    assert_assigned_types(
        content,
        &[
            ("$overridden", "array{scheme: string, query: array<string>}"),
            (
                "$wide",
                "array{a?: int, b?: string, c?: bool, d?: float, e?: null, f?: object}",
            ),
            ("$added", "array{z: 1, a?: string}"),
            ("$eitherValue", "array{a: 1|string}"),
            ("$afterMap", "array{a?: string|int, ...<string, int>}"),
            ("$copied", "array{a?: string, ...<string, int>}"),
            ("$overUnsealed", "array{a: true|string, ...<string, int>}"),
            ("$written", "array{a: 1}"),
            ("$union", "array{a?: int, b?: string}"),
            ("$shifted", "array{name?: string, 0: true|int, 1?: true}"),
            ("$oneOf", "array{a: true|'s', b?: 's', ...<int, int>}"),
        ],
    );
}

#[test]
fn spread_of_optional_string_keys_is_checked_per_key() {
    let content = r#"<?php
/**
 * @param array{scheme: string, query: array<string>} $base
 * @param array{scheme?: string, query?: array<string>} $parts
 */
function probe(array $base, array $parts): void {
    $merged = [...$base, ...$parts];
    strtolower($merged['scheme']);
    strtolower($merged['query']);
}
"#;
    let diagnostics = collect_diagnostics_with(
        &create_test_backend_with_full_stubs(),
        content,
        Backend::collect_argument_type_diagnostics,
    );
    let messages: Vec<&str> = diagnostics
        .iter()
        .map(|d| message_text(&d.message))
        .collect();
    assert_eq!(
        messages,
        ["Argument 1 ($string) expects string, got array<string>"]
    );
}

# PHPantom — Bug Fixes

Every bug below must be fixed at its root cause. "Detect the
symptom and suppress the diagnostic" is not an acceptable fix.
If the type resolution pipeline produces wrong data, fix the
pipeline so it produces correct data. Downstream consumers
(diagnostics, hover, completion, definition) should never need
to second-guess upstream output.

Each entry below carries an **Impact · Complexity** rating using the same
scale defined in [`docs/todo.md`](../todo.md), but a bug's row lives
**here only** — do not add or link a bug entry to `docs/todo.md`'s sprint
or backlog tables. This file is its own list, not a domain document
sprint items draw from: whenever it holds anything, that is actively
addressed, independently of sprint planning.

Bugs land here from wherever they surface: found while working on another
task, or sweeps of the sample projects under `projects/`. Entries are
grouped by the mechanism that has to change, not by the symptom that
surfaced: one entry is one root cause, however many shapes it shows up in.

## Crashes

No outstanding items.

## Type comparison

No outstanding items.

## Conditional return types

### B1112. A conditional type as a callable's parameter type does not parse

**Impact: Low · Complexity: Low (upstream in mago)**

```php
/** @return \Closure($value is null ? int : string): void */
function makeConditional(?string $value): \Closure {}

$conditional = makeConditional(null);   // `Closure`, should be `Closure(int): void`
```

`mago-phpdoc-syntax` 1.66 reads a callable parameter that starts
with a variable as an untyped named parameter (`callable($x)`), so the
conditional's `is` comes where it expects `,` or `)` and the whole type
fails to parse. 1.64 parsed it as a conditional type.

**Fix:** submitted upstream as
[carthage-software/mago#3112](https://github.com/carthage-software/mago/pull/3112).
Once a release includes it, bump the mago pins and drop the SKIP on the
ported Psalm fixture `tests/psalm_assertions/callable.php`, which marks it
with this entry's title and passes against the patched parser.

## Standard-library return types

### B1149. `get_declared_classes()` and `Redis::pipeline()` are typed too loosely

**Impact: Low-Medium · Complexity: Low**

```php
foreach (get_declared_classes() as $class) {
    new ReflectionClass($class);       // expects class-string, got string
}

if (!$pipeline = $redis->pipeline()) { throw new Exception(); }
$callback($pipeline);                  // `true|Redis`, should be `Redis`
```

`get_declared_classes()`, `get_declared_interfaces()` and
`get_declared_traits()` return `list<class-string>`. phpredis returns the
object itself or `false` from `pipeline()`, never `true`; the stub's
`bool|Redis` says otherwise (PHPStan makes that union benevolent).
Correct them in `src/stub_patches/` and upstream in phpstorm-stubs.

### B1150. `array_flip()` of a union of shapes loses its string keys

**Impact: Low · Complexity: Low**

```php
/** @param array{X: 'x', Y: 'y'}|array{Z: 'z'} $aliases */
function f(array $aliases): void {
    array_flip($aliases);   // array<int|string, string>, should be keyed by 'x'|'y'|'z'
}
```

One shape gives `array<'x'|'y', 'X'|'Y'>`, which keeps the keys but not
the pairing: PHPStan gives `array{x: 'X', y: 'Y'}`, and a union of two such
shapes for the example. The union arises from a nested
`foreach` over a constant, so the flipped array no longer fits an
`array<string, string>` parameter.

## Narrowing

### B1145. A check on a key of a nested array does not reach the outer shape

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param array{a: array{b?: string}} $data */
function f(array $data): void {
    if (isset($data['a']['b'])) {
        $data;   // `array{a: array{b?: string}}`, should be `array{a: array{b: string}}`
    }
}
```

`$data['a']['b']` itself is narrowed, but the array it is read from is not.
The same goes for `!empty()`, a failed `empty()`, a plain truthy test and
`is_string()`. `write_offset_into_enclosing_shapes` in
`forward_walk/cond_narrowing/assertions.rs` carries such a proof outward
and serves assertions and `array_key_exists()` already.

### B1151. A checked element of `A[]|B[]` in a loop makes the array `never`

**Impact: Low-Medium · Complexity: Medium**

```php
/** @param string[]|Foo[] $items */
function f(array $items): void {
    foreach ([0, 1] as $i) {
        if (!array_key_exists($i, $items)) { return; }
        if (!$items[$i] instanceof Foo) { return; }
    }
    $items;   // `never`, so `$items[2]->name()` is "Cannot call method on never"
}
```

It takes both checks and the loop: without `array_key_exists()`, without
the loop, or with `array<string|Foo>`, the type survives. PHPUnit's
`assertArrayHasKey()` followed by `assertInstanceOf()` is the same shape.

### B1152. `!== ''` on an `array-key` does not leave `non-empty-string`

**Impact: Low · Complexity: Low**

```php
/** @param array-key $key */
function f($key): void {
    if ($key === '') { return; }
    $key;   // `array-key`, should be `int|non-empty-string`
}
```

`int|string` narrows correctly. Keys from `array_keys()` are
`array-key`, so a later `is_string()` gives `string` and a
`non-empty-string` parameter rejects it.

## Array types

### B1153. A loop that replaces every element keeps the old element type after a `continue`

**Impact: Medium · Complexity: Medium**

```php
/** @param list<string|Foo> $items */
function f(array $items, array $untyped): void {
    foreach ($items as $i => $item) {
        if (!is_string($item)) { continue; }
        $items[$i] = new Foo();
    }
    $items;     // `list<string|Foo>`, should be `list<Foo>`

    foreach ($untyped as $i => $item) { $untyped[$i] = new Foo(); }
    $untyped;   // `non-empty-array`, should be `array<Foo>`
}
```

A loop that writes `$items[$i]` unconditionally already gives the new
element type. At a `continue`, the element at the loop's own key is what
the value variable was narrowed to there (`Foo`), so the result is the
union of the element type over every path that ends an iteration. For an
array without a declared element type the written type is lost, and the
array is said to be non-empty although the loop may not have run.

## Enums

### B1148. A variable holding `from()` of a known value has no members

**Impact: High · Complexity: Low**

```php
enum Suit: string {
    case Hearts = 'h';
    case Spades = 's';
    public function label(): string { return $this->name; }
}
function f(Card $card, string $raw): void {
    $a = Suit::from('h');
    $a->label();                       // type of $a could not be resolved
    $b = Suit::from($card->suit->value);
    $b->label();                       // same, `$b` is `Suit::Hearts|Suit::Spades`
    Suit::from('h')->label();          // works
    $c = Suit::from($raw);
    $c->label();                       // works, `$c` is `Suit`
}
```

The case types themselves are right (an argument check prints them), and a
variable narrowed to a case by `===` has its members, so the types
`from()` and `tryFrom()` return are not backed by the enum's class the way
the narrowed ones are. Integer-backed enums are affected too.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B1154. `static<K, V>` on a subclass without templates keeps the parent's key type

**Impact: Medium-High · Complexity: Medium-High**

```php
/** @extends Collection<int, Price> */
final class PriceCollection extends Collection {}

$byMarket = $prices->keyBy(fn (Price $price): string => $price->market);
$byMarket->get('dk');   // Argument 1 ($key) expects int|null, got 'dk'
```

`keyBy()` returns `static<TNewKey, TValue>`. `PriceCollection` declares no
templates, so the result stays a plain `PriceCollection` and its inherited
members read `TKey` as the `int` of its `@extends`. The object really is a
`PriceCollection` keyed by strings, so the class must be kept while the
members it inherits use the `static<…>` arguments. `groupBy()` has the same
problem. PHPStan types the result the same way and stays silent only
because it does not check a `TKey|null` parameter strictly.

### B1155. `@implements` on an anonymous class is not read

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @template T of Node */
interface Rule { /** @param T $node */ public function process(Node $node): void; }

return new /** @implements Rule<ClassNode> */ class implements Rule {
    public function process(Node $node): void { $node; }   // `Node`, should be `ClassNode`
};
```

The docblock between `new` and `class` is where PHPStan reads it from.
`@extends` and `@use` there need the same.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

### B1147. A call through a property or an array element does not check its arguments

**Impact: Medium · Complexity: Low-Medium**

```php
/** @var \Closure(string): string */
private \Closure $format;

/** @param list<\Closure(string): string> $all */
public function run(array $all): void
{
    ($this->format)(1);              // nothing, should expect string
    $all[0](1);                      // nothing, should expect string
    $all[0]();                       // nothing, should expect 1 argument
    $format = $this->format;
    $format(1);                      // reported
}
```

The same closure called through a variable is checked, for both argument
types and argument count. The return type of the direct call is already
known, so only the callee lookup behind the argument checks is missing
these two shapes. See `src/type_engine/call_resolution/callable_target.rs`
and `src/symbol_map/extraction/subject_text.rs`.

The php-typing-conformance test `callables_array_element_signature` is
partly enforced because of this.

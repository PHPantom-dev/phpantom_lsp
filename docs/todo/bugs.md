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

### B1155. An expression read in place misses what the walk knows about it

**Impact: Medium · Complexity: Medium**

```php
function f(string $path): void {
    if (is_readable($path)) {
        is_readable($path);   // in place: `bool`; assigned to a variable: `true`
    }
}
```

`Backend::expression_type_at` resolves the expression with the generic
resolver, reading each variable in it at its own position, while an
assignment resolves its right-hand side inside the walk, against the
scope the walk reached. So what the walk records about an expression
rather than a variable (a call a condition proved, here) is missing in
place. A `void` call also reads as `void` in place and as `null` once
assigned. Reading every `assertType()` expression in place instead of
through an assigned variable shows the size of it: 634 assertions in 169
files of the ported suites come out differently, which is why the
assertion runner still assigns to a variable.

### B1159. `instanceof` on an entry keeps the shapes whose entry cannot be an object

**Impact: Low · Complexity: Low**

```php
/** @param array{0: string}|array{0: Foo} $items */
function f(array $items): void {
    if ($items[0] instanceof Foo) {
        $items;   // `array{0: string}|array{0: Foo}`, should be `array{0: Foo}`
    }
}
```

The shapes of a union are only told apart when the check and the entry
are both scalars, so a class check never drops a shape whose entry is a
string. A variable key (`$items[$i]`) does not reach the shapes at all.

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

### B1156. `static<K, V>` far above a subclass's binding keeps the old types

**Impact: Low-Medium · Complexity: Medium**

```php
/** @extends Collection<int, Price> */
final class PriceCollection extends Collection {}
```

A subclass that declares no templates takes the arguments of a `static<…>`
return in place of its `@extends` binding when the method comes from the
class it binds, or from a class, interface or trait that one names in its
own `@extends`, `@implements` or `@use`. A method declared further up,
such as on an interface the bound class only reaches through another
interface, still gives the subclass under its old binding. So does a
subclass that names no binding at all (`class UserBuilder extends
Builder {}`). Following the template mapping through the whole chain would
cover both.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.

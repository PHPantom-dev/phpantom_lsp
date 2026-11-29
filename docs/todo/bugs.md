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

No outstanding items.

## Standard-library return types

### B947. A `preg_match()` capture group's text is typed `string`, not by what the group matches

**Impact: Low · Complexity: Medium**

```php
if (preg_match('~(?<AB>.)~', $s, $m) === 1) {
    $m['AB'];   // string, should be non-empty-string
}
if (preg_match('/^(\d+)$/', $s, $m)) {
    $m[1];      // string, should be numeric-string
}
```

A group of fixed texts is typed by them, but any other group is a plain
`string`, even where every match is non-empty (`.`, a negated class, a
`+`) or numeric (`\d+`). PHPStan reads both off the pattern.

**Fix:** type a group's text by the shortest match it allows and by the
characters it can hold. `// SKIP` lines in `tests/phpstan_nsrt/bug-11699.php`,
`count-type.php` and `bug-14314.php`.

## Narrowing

### B921. `array_key_exists()` on a generic array does not record the key

**Impact: Low · Complexity: Medium**

```php
/** @param array<int, string> $arr */
if (array_key_exists(17, $arr)) {
    $arr;                                       // non-empty-array<int, string>, should be array{17: string, ...<int, string>}
    array_intersect_key($arr, [17 => 'bar']);   // array<17, string>, should be array{17: string}
}
```

A proved key is recorded only on a shape that already lists it, so a
generic array forgets it (PHPStan's `hasOffset()`), and functions that
keep keys, such as `array_intersect_key()` or an `array_splice()` that only
inserts, cannot carry it on. Narrowing to an
unsealed shape is the natural fix, but the branch joins that used to absorb
a bare `non-empty-array` alternative into its typed sibling no longer do
once the sibling is a shape, and the unsealed shape's widened key
generalises the listed key to `int`, losing a tail of `int<0, max>`.
`// SKIP` lines in `tests/phpstan_nsrt/array-intersect-key.php`,
`tests/phpstan_nsrt/array_splice.php` and the `hasOffset` lines of
`bug-12393b.php`.

### B785. Comparing an array with `array_filter()` of itself narrows nothing

**Impact: Low · Complexity: Medium**

```php
if (is_array($c) && $c === array_filter($c, 'is_string', ARRAY_FILTER_USE_KEY)) {
    $c;     // array, should be array<string, mixed>
}
$args = [$one, $two];                       // array{string, string}
assert(array_filter($args) === $args);
$args;      // array{string, string}, should be array{non-falsy-string, non-falsy-string}
```

**Fix:** when an identity comparison has a side whose type is a narrowing of
the other variable, narrow the variable to it. `// SKIP` lines in
`tests/phpstan_nsrt/bug-6329.php` and `bug-8373.php`.

### B940. A failed check on `mixed` does not record what it ruled out

**Impact: Low · Complexity: Medium**

```php
function f($foo) {
    if (array_is_list($foo)) { … } else {
        $foo;   // mixed, should be mixed~list
    }
}
```

PHPStan carries a subtracted type (`mixed~list`, `mixed~null`) so a later
check knows which values are already gone. PHPantom has no subtraction, so
the branch where a check on an untyped value failed keeps plain `mixed`.

**Fix:** add a subtracted form of `mixed` and let the inverse of a type check
on `mixed` produce it. `// SKIP` lines in
`tests/phpstan_nsrt/array-is-list-type-specifying.php`,
`assert-docblock.php`, `equal-narrow.php`, `count-type.php`, and the
`mixed~null` lines of `bug-12393.php` and `bug-12393b.php`, where a `mixed`
checked against `null` and written to a `?array` property keeps the `null`.

### B948. `sort()` and `array_splice()` keep the checks that read the array they rewrite

**Impact: Low · Complexity: Low-Medium**

```php
/** @param array<int, string> $arr */
if (array_key_exists(1, $arr)) {
    sort($arr);
    array_key_exists(1, $arr);   // true, should be bool
}
```

A by-reference builtin that rewrites an array (`sort()`, `array_splice()`)
gives the array its new type, but a remembered call that reads it, such as
`array_key_exists(1, $arr)`, stays as it was: `[1 => 'x']` sorts to
`[0 => 'x']`. An assignment drops every key that reads the variable, but
which facts survive depends on the call: a key-preserving `asort()` keeps
`$arr['k']` and `count($arr)`, a renumbering `sort()` keeps only the count.

**Fix:** have each by-reference array builtin forget the remembered facts
its rewrite can change, and no others.

### B944. `is_object()` does not narrow a `callable`

**Impact: Medium · Complexity: Low**

```php
function reflect(callable $callable): void {
    if (is_object($callable) && !$callable instanceof \Closure) {
        new \ReflectionObject($callable);   // Argument 1 ($object) expects object, got callable
    }
}
```

A `callable` may be a string, an array or an object, so `is_object()` leaves
the objects among them (PHPStan's `callable&object`), but the check leaves
the parameter a plain `callable` and the call is reported. The Symfony demo
application's `src/Twig/SourceCodeExtension.php` reports it.

## Array types

### B767. A value written into an array inside a loop loses its literals

**Impact: Low · Complexity: Medium**

```php
$ints = [];
foreach ($xs as $x) { $ints[] = rand(0, 1) ? 1 : 2; }
// list<int>, should be list<1|2>
```

`loop_written_value` widens every non-constant value written into an array
in a loop body to its base type, so that a value that grows on each pass
(`$s .= 'x'`) cannot keep the walk from settling. A literal union that is
the same on every pass loses its literals too, including one that reads
nothing the loop changes.

The same widening turns a counter kept in an array entry
(`$counts[$k]++`) into `int` rather than `int<1, max>`.

**Fix:** widen only what the loop's own fixed-point walk shows to grow
between passes, as `widen_grown_locals` does for variables. `// SKIP`
lines in `tests/phpstan_nsrt/foreach-loop-variables.php` and
`constantTypes.php`.

**Upstream cases** (PHPStan `nsrt/`, 27 assertions): `bug-9753.php` (3), `bug-8924.php` (3), `bug-5316.php`, `bug-12274.php`, `has-offset-type-bug.php` (7), `shopware-connection-profiler.php` (3), `array-keys-branches.php` (3), `generalize-scope.php`.

### B945. A write below an entry a dynamic key may add treats every entry as the one written

**Impact: Low · Complexity: Medium**

```php
/** @param array<int, array{add: list<string>}> $changes */
function f(array $changes, int $id): void {
    $changes[$id]['del'][] = 'x';
    $changes;   // non-empty-array<int, array{add: list<string>, del: array{'x'}}>
}
```

The written entry replaces the element type, so every entry reads as
holding `del`. The entries the write did not touch still hold
`array{add: list<string>}`, and when `$id` is a new key the entry it creates
holds only `array{del: array{'x'}}`. Two loops that each write their own key
below the same dynamic key (`$arr[$id]['foo'][] = …`, then
`$arr[$id]['bar'][] = …`) therefore never leave an entry holding just the
second key. PHPStan spells the result `non-empty-array{foo?: …, bar?: …}`,
which also needs a shape to carry a `non-empty` flag (B937 under Array
types).

**Upstream cases** (PHPStan `nsrt/`, 5 assertions): `bug-12078.php` (3), `bug-10025.php` (2).

### B946. Appending a value with no type drops the whole write

**Impact: Low · Complexity: Low-Medium**

```php
function untyped($row) {}

$changes = [];
foreach ($rows as $row) {
    $changes[$row['id']]['add'][] = untyped($row);
}
$changes;   // array{}, should be array<array{add: non-empty-list<mixed>}>
```

An append whose value resolves to no type leaves the variable alone, so
that a call the engine could not type does not widen a tracked `list<User>`
to `list<mixed>`. Below other keys that also drops the entries the write
adds on the way down, and the array reads as empty.

**Fix:** record the keys the write adds, with `mixed` at a level that held
nothing yet, and keep the element type of a level that already holds one.

**Upstream cases** (PHPStan `nsrt/`, 2 assertions): `bug-10640.php` (2; the
second also needs B945).

### B943. A `foreach` over a list of names does not tie each value to the key it writes

**Impact: Medium · Complexity: Medium**

```php
/** @param array{flags?: int, extends?: Name|null, implements?: Name[]} $subNodes */
function make(array $subNodes): void {}

$subNodes = [];
foreach (['flags', 'extends', 'implements'] as $name) {
    $subNodes[$name] = $node->$name;
}
make($subNodes);
// Argument 1 ($subNodes) expects array{flags?: int, …}, got
// array{flags: int|Name|null|array<Name>, extends: int|Name|null|array<Name>, …}
```

Each pass writes the property it names under that same name, but the loop
variable holds every name at once, so each key takes every property's type
and the call is reported. PHPStan's own `src/Node/AnonymousClassNode.php`
reports it.

**Fix:** walk the body of a `foreach` over a short list of literals once per
entry, with the loop variable bound to that entry, and join the passes.

### B794. An append after `unset()` of the last entry reuses its index

**Impact: Low · Complexity: Low-Medium**

```php
$a = [1, 2, 3];
unset($a[2]);
$a[] = 4;
$a;   // array{1, 2, 4}, should be array{0: 1, 1: 2, 3: 4}
```

PHP keeps an array's next free index when an entry is removed, so the
append lands at `3`. The shape left by the `unset()` is positional and has
forgotten that index.

**Fix:** have the shape remember the next free index once an `unset()` has
removed the entry that set it, and let an append read it. `// SKIP` line in
`tests/phpstan_nsrt/array-is-list-unset.php`.

### B797. Writing the offset after a known one turns a list into an array

**Impact: Low · Complexity: Low-Medium**

```php
/** @param list<int> $list */
function f(array $list): void {
    if (isset($list[5])) {
        $list[6] = 21;
    }
    $list;   // list<int>|non-empty-array<int, int>, should be list<int>
}
```

A write to an integer key a list may not have breaks its key order in
general, but once the previous index is known to exist the write extends the
list or overwrites an entry, and either way it stays a list.

**Fix:** keep a list a list when the written index is one past an index a
condition proved set. `// SKIP` lines in `tests/phpstan_nsrt/list-type.php`.

**Upstream cases** (PHPStan `nsrt/`, 23 assertions): `bug-12274.php` (10), `bug-14245.php` (10), `for-loop-expr.php` (2), `bug-10089.php`.

### B805. `array_chunk()` of a shape with an optional entry over-counts each piece

**Impact: Low · Complexity: Low-Medium**

```php
/** @var array{a: 0, b?: 1, c: 2, d: 3} $arr */
array_chunk($arr, 1);
// array{0: array{0}, 1?: list{0?: 1|2, 1?: 2}, 2?: …}, should have
// every piece required and each holding one entry
```

Cutting a piece past an optional entry keeps both the entry and the one
that takes its place when it is missing, so a piece can read as holding one
entry more than its length, and a piece that is always there as optional. A
last piece holding only the optional entry reads as optional with its entry
optional too, where PHPStan keeps the piece: `array_chunk()` of
`array{A, B, 2?: C}` by 2 is `array{0: array{A, B}, 1?: list{0?: C}}`
rather than `array{array{A, B}, array{0?: C}}`.

**Fix:** when a piece is cut past an optional entry, give each position the
values that can land there instead of keeping both entries. `// SKIP` lines
in `tests/phpstan_nsrt/array-chunk.php` and `array-chunk-php81.php`.

### B860. References into array elements are not tracked

**Impact: Medium · Complexity: Medium**

```php
$a = 1;
$b = [&$a];
$b[0] = 2;
$a; // got 1, should be 2
```

References to locals are tracked, but not when the `&$var` sits inside an array literal.

It also shows as:

- Passing an array offset to a by-reference parameter does not update the offset
- Inside a by-reference `foreach`, a write to the value is not seen through the array
- Passing a variable to a closure's by-reference parameter keeps its old type

**Cases** (PHPStan `nsrt/`, 38 assertions): `bug-14333.php` (23), `bug-5077.php` (6), `overwritten-arrays.php` (4), `bug-11846.php` (2), `bug-5615.php` (2), `bug-11322.php`.

### B937. `non-empty-` is dropped from an array shape whose entries are all optional

**Impact: Low · Complexity: Low-Medium**

```php
/** @param non-empty-array{0?: string, 1?: int} $b */
$b;   // array{0?: string, 1?: int}, should be non-empty-array{0?: string, 1?: int}
```

A shape has no way to say it is non-empty other than a required entry, so
the promise that one of the optional entries is there is lost.

**Fix:** let a shape carry a `non-empty` flag (PHPStan intersects it with
`NonEmptyArrayType`), set it from the docblock and from narrowing such as
`if ($shape)`, and print it as `non-empty-array{…}`. `// SKIP` line in
`tests/phpstan_nsrt/array-shape-list-optional.php`.

### B931. A `T[]` docblock type joined with `iterable` or a `Traversable` class reads as an array

**Impact: Medium · Complexity: Medium**

```php
/**
 * @param Bar[] $a
 * @param Bar[]|Collection $b
 * @param string[]|iterable $c
 */
function f(iterable $a, Collection $b, $c) {
    $a;   // array<Bar>, should be iterable<Bar>
    $b;   // array<Bar>|Collection, should be iterable<Bar>&Collection
    $c;   // array<string>|iterable, should be iterable<string>
}
```

The legacy `T[]|Traversable` spelling means "a collection of `T`", and a `T[]` docblock on a native `iterable` widens to `iterable<T>`. PHPantom keeps the docblock as written, so `$a` claims to be an array (a `Generator` argument would be accepted by PHP), `$a[0]` reads as `Bar` instead of `mixed`, and a union member the native type rules out (`array<Bar>` on a `Collection` parameter, `Collection` on an `array` one) survives. An `@return` docblock against a native `iterable` return type has the same problem. Once `Foo[]|Bar[]|Collection|array` on a native `array` reduces to `array`, the `foreach` over it should also leave it `non-empty-array` inside the body.

**Fix:** when a docblock type is reconciled with the native type, fold `T[]` members into an `iterable` or `Traversable` member of the same union (`iterable<T>`, `Collection&iterable<T>`), widen a lone `T[]` to `iterable<T>` under a native `iterable`, and drop members the native type excludes.

**Cases** (PHPStan `nsrt/`, 15 assertions): `iterable.php` (15).

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B771. `@phpstan-self-out` skips `$this` and a `@return $this` result

**Impact: Low · Complexity: Medium**

```php
/** @template T of object */
class Foo {
    /**
     * @template U of object
     * @param class-string<U> $class
     * @return $this
     * @phpstan-self-out static<T&U>
     */
    public function add(string $class) { return $this; }
}

/** @param Bar<A> $bar */
function f(Bar $bar): void {
    $bar->add(B::class);    // Bar<A>, should be Bar<A&B>
    $bar;                   // Bar<A&B>
}
// and inside Bar: $this->add(A::class); $this  → Bar, should be Bar<A&T>
```

The self-out type is applied to a variable receiver after the call, but not
to the value the call returns when that is `$this`, nor to `$this` itself
when the method is called on it inside the class.

**Fix:** apply the self-out type to `$this` in the class body, and give a
`@return $this` call the receiver's post-call type. `// SKIP` lines in
`tests/phpstan_nsrt/bug-12575.php`.

### B936. An array spread into a template parameter binds nothing

**Impact: Low · Complexity: Low-Medium**

```php
/** @template T @param T $t @return T */
function generic($t) { return $t; }

/** @param list<string> $p */
function f(array $p) {
    generic(...$p);                                   // mixed, should be string
    call_user_func('generic', ...$p);                 // T, should be string
}
```

A spread argument fills the parameters it lands on with the array's value
type, but template binding skips it, so a template only that parameter names
stays unbound.

**Fix:** bind a template from a spread argument's element type for each
parameter the spread can reach. `// SKIP` line in
`tests/phpstan_nsrt/call-user-func.php`.

### B934. An asserted generic array or iterable type keeps the subject's element type

**Impact: Low · Complexity: Low-Medium**

```php
/**
 * @template ExpectedType of object
 * @param class-string<ExpectedType> $class
 * @phpstan-assert iterable<ExpectedType|class-string<ExpectedType>> $value
 */
function allIsInstanceOf($value, string $class): void {}

/** @param array<object> $objects */
function f(array $objects, $mixed) {
    allIsInstanceOf($objects, stdClass::class);
    $objects;   // array<object>, should be array<mixed, stdClass>
    allIsInstanceOf($mixed, stdClass::class);
    $mixed;     // iterable, should be iterable<class-string<stdClass>|stdClass>
}
```

A `@phpstan-assert` naming a class narrows the subject to it, but one naming
a generic `iterable<…>` or `array<…>` is applied by container kind alone, so
the element type it promises is lost.

**Fix:** intersect the subject's element type with the asserted one when the
assertion is a generic array or iterable. `// SKIP` lines in
`tests/phpstan_nsrt/assert-methods.php`.

### B871. Inside its declaring scope a template-typed value shows the template's bound instead of the template

**Impact: Low · Complexity: Low-Medium**

```php
/** @template T of A|B|C */
abstract class HelloWorld {
    /** @return T */ abstract protected function getObject(): A|B|C;
    function f() { $o = $this->getObject(); $o; } // got A|B|C, should be T of A|B|C
}
```

Inside the class or function that declares it, a template is replaced by its bound, so narrowing gives the bound's members (`C` instead of `T of C`). Mostly a display difference for hover, but it also loses the link back to `T` for return-type checks. bug-6591.php additionally shows the bound kept beside the narrowed type after the branches join (`UpdatableInterface|T`).

**Cases** (PHPStan `nsrt/`, 12 assertions): `bug-6566-types.php` (6), `bug-6591.php` (4), `bug-12989.php`, `bug-9939.php`.

### B872. Generic callable types (`Closure<T>(T): T`) are not supported

**Impact: Low · Complexity: Medium**

```php
/** @param Closure<TRet of mixed>(TRet $val): TRet $c */
function f(Closure $c, int $i) {
    $c;       // Closure, should be Closure<TRet>(TRet): TRet
    $c($i);   // mixed, should be int
}
```

Callable/Closure types with their own template list are not parsed, so the signature is lost and calls cannot bind the per-call template (also when returned from a generic function or nested).

**Cases** (PHPStan `nsrt/`, 12 assertions): `generic-callables.php` (12).

### B874. `static<…>` on an inherited method fills the calling class's templates positionally instead of through `@implements`/`@extends`

**Impact: Low · Complexity: Low-Medium**

```php
/** @template T @template U */ interface Foo { /** @return static<T, U> */ function fluent(); }
/** @template T @implements Foo<float, T> */ abstract class I2 implements Foo {}
/** @param I2<int> $s */ $s->fluent();   // I2<float, int>, should be I2<int>
/** @extends A<int, string> */ class B extends A {}
(new B)->doFoo();                       // B<int, string>, should be B
```

The arguments of `static<...>` are written in the declaring class's template order and must be mapped back through the `@implements`/`@extends` arguments to the calling class's own templates (none for a non-generic subclass).

**Cases** (PHPStan `nsrt/`, 8 assertions): `generic-static.php` (8).

### B875. A value typed by an enclosing template turns into the template's bound when it flows through a call

**Impact: Low · Complexity: Low-Medium**

```php
/** @template T of DateTime|DateTimeImmutable @param T $d @return T */
function m($d) {
    $d = $d->modify('+1 day');   // DateTime|DateTimeImmutable, should be T
}
// passing class-string<T> to a callee @template U @param class-string<U> @return U gives T's bound, should be T
```

A `static` return on a template-typed receiver, and a callee template bound from an outer template, are both resolved through the bound instead of keeping the outer template.

**Cases** (PHPStan `nsrt/`, 5 assertions): `bug-7987.php` (3), `bug-6609-83.php` (2).

### B879. A property typed by a template whose bound mixes classes and scalars keeps only the class members inside the class

**Impact: Low · Complexity: Low**

```php
/** @template T of string|\Stringable|array<string|\Stringable>|Combinator|null */
class CssValue {
    /** @param T $value */ public function __construct(private readonly mixed $value) {}
    function f() { $this->value; } // got Stringable|Combinator, should be T of array<...>|Combinator|string|Stringable|null
}
```

The scalar, array and null members of the bound are dropped, so `is_array()` narrowing gives bare `array`. This is a wrong type, not only the template-label display difference.

**Cases** (PHPStan `nsrt/`, 4 assertions): `bug-9939.php` (4).

### B880. A generic class extending `FilterIterator` built from a closure's generator leaves the generator's template names unresolved

**Impact: Low · Complexity: Low-Medium**

```php
$gen = static function (): Generator { yield true => true; };
$it = new FooFilterIterator($gen()); // @extends FilterIterator<TKey, T, Iterator<TKey, T>>
$it->key(); // got TKey, should be bool
```

Raw template names (`TKey`, `TYield`) reach hover. The generator's key and value types are inferred from the `yield`s by PHPStan; PHPantom neither infers them nor falls back to the bound.

**Cases** (PHPStan `nsrt/`, 4 assertions): `bug-7519.php` (4).

## Framework names in strings

No outstanding items.

## Name resolution

### B888. A class-level `@method` or `@property` tag does not override a real member

**Impact: Low · Complexity: Low (needs a decision first)**

```php
/** @method string sayHi() */
class HelloWorld extends ParentClass {} // ParentClass::sayHi(): int
(new HelloWorld())->sayHi(); // got int, PHPStan says string
```

PHPStan lets a class's `@method` tag win over a method from the class itself,
its parent or a used trait, and lets a `@property` tag narrow an inherited
public property when the native type accepts the tag's type (`?int`
re-declared `@property int` reads as `int`).

This deliberately conflicts with an earlier decision: PHP only reaches
`__call()` / `__get()` when no accessible member exists, so PHPantom lets the
real member win. Laravel test bases that carry an imprecise
`@method MockInterface mock(...)` next to the framework's real `mock()` are the
motivating case. `mock_helpers_survive_an_imprecise_method_tag_on_the_test_base`
and `test_property_tag_overrides_inherited_non_public_property` encode it.
Either keep the current rule and drop these cases, or follow PHPStan and
rewrite those tests.

**Cases** (PHPStan `nsrt/`, 5 assertions): `bug-3142.php` (3), `bug-6001.php`, `override-property-union-type-with-tag-subtype.php`.

## Code actions

No outstanding items.

## Miscellaneous

### B949. Dividing an integer range by a literal gives `int|float`

**Impact: Low · Complexity: Low**

```php
/** @param int<min, 30> $n */
function f(int $n): void {
    $n / 5;   // int|float, should be float|int<min, 6>
}
```

Division of two literals folds, but a range divided by a literal keeps
neither bound, though the integer results lie in the range divided.

**Fix:** divide the range's bounds by the literal for the integer half of
the result. `// SKIP` lines in `tests/phpstan_nsrt/math.php`.

### B950. The string form of an integer or a float is a bare `numeric-string`

**Impact: Low · Complexity: Low-Medium**

```php
/** @param int<5, 10> $range */
function f(int $i, int $range, float $f, \BcMath\Number $n): void {
    (string) $i;       // numeric-string, should be lowercase-string&numeric-string&uppercase-string
    (string) $range;   // numeric-string, should be '10'|'5'|'6'|'7'|'8'|'9'
    (string) $f;       // numeric-string, should be numeric-string&uppercase-string
    (string) $n;       // string, should be non-empty-string&numeric-string
}
```

Digits have no case, so PHPStan marks an integer's string both lowercase and
uppercase, spells out the strings of a small range, and knows what a
`BcMath\Number` converts to. PHPantom's conversions stop at
`numeric-string`, which also reaches the decimal strings that find an `int`
array key and the scalars a weakly typed property converts.

**Fix:** carry the case accessories on the string forms of numbers, spell
out a small range, and type `BcMath\Number`'s string. `// SKIP` lines in
`tests/phpstan_nsrt/bug-12393b.php`, `bug-12393b-php84.php`,
`array-key-exists.php` and `key-exists.php`.

### B942. Concatenating or interpolating a float zero assumes positive zero

**Impact: Low · Complexity: Low-Medium**

```php
function f(float $n): void {
    if ($n === 0.0) {
        (string) $n;   // '-0'|'0'
        'x' . $n;      // 'x0', should be 'x-0'|'x0'
        "$n";          // '0', should be '-0'|'0'
    }
}
```

`0.0 === -0.0`, so a float zero a comparison narrowed to may have either
sign, and the two print differently. The `(string)` cast reads it that way,
but concatenation and interpolation fold each operand to a single string,
which for a float zero is `'0'`.

**Fix:** let the scalar folds behind concatenation and interpolation take
both spellings of a float zero, the way the cast does.

### B939. `self` in a docblock an override inherits means the called class

**Impact: Medium · Complexity: Low-Medium**

```php
interface Record {
    /** @return array|array[]|self|self[]|null */
    public function relation(string $name): self|array|null;
}
abstract class Base implements Record {
    public function relation(string $name): Record|array|null { return null; }
}
final class Book extends Base {}

$book->relation('author');
// array|array<array>|Book|array<Book>|null, should be array|array<array>|Record|array<Record>|null
```

When an override with no docblock of its own takes a richer `@return` from
an ancestor, the `self` in it is bound to the class the method is called on
instead of the class that wrote the docblock. With a final receiver,
`$r instanceof Author` then narrows to `never` and the member access after it
is reported. This is Yii's `ActiveRecordInterface::relation()`, and it makes
`phpantom_lsp analyze --project-root examples/yii` report `Cannot access
property $name on never` at `src/Catalog/BookCatalog.php:50` instead of
`[OK] No errors`. With `@return array|self|null` the same call gives
`Record|array|null`.

**Fix:** bind a bare `self` in an inherited docblock type to the ancestor
that declared it before the override takes it, leaving `static` and `$this`
to the call site. Check that a fluent interface documented with
`@return self` still chains the way users expect.

### B931. `$this` inside a static closure takes the `@param-closure-this` type

**Impact: Low · Complexity: Low**

```php
class Foo {
    /** @param-closure-this Some $cb */
    public function run(callable $cb) {}
    function t() {
        $this->run(static function () { $this; }); // got Some, should be undefined
    }
}
```

A static closure has no `$this`, whatever the parameter it is passed to says
about binding one. PHPantom binds it anyway, and outside a
`@param-closure-this` call it falls back to the enclosing class.

**Fix:** treat `$this` as undefined inside a `static function` or `static fn`.
`// SKIP` lines in `tests/phpstan_nsrt/param-closure-this.php`.

### B932. A late-bound `$this` or `static` is shown as the plain class

**Impact: Low · Complexity: Low-Medium**

```php
class Bar extends Foo {   // Foo: @param-closure-this static $cb on paramClosureStatic()
    function t() {
        $this;                                              // Bar, should be $this(Bar)
        $this->paramClosureStatic(function () { $this; }); // Bar, should be static(Bar)
    }
}
```

`$this` in a method body, and a closure bound through
`@param-closure-this static`, both stand for whichever subclass the call runs
on. PHPantom collapses them to the declaring class, so a `@return static`
called on them reads as that class too.

**Fix:** keep `$this` and a `static` closure binding late-bound over the
enclosing class. `// SKIP` lines in `tests/phpstan_nsrt/param-closure-this.php`.

### B933. A closure whose `$this` is rebound still invalidates the caller's `$this` narrowing

**Impact: Low · Complexity: Low-Medium**

```php
assert($this->prop !== null);
$this->runNow(function () { $this->voidMethod(); }); // @param-closure-this Some, @param-immediately-invoked-callable
$this->prop;   // ?string, should be string
```

Inside the closure `$this` is a `Some`, so calling a method on it cannot
change the caller's `$this`. PHPantom treats the call as one on the caller's
own `$this` and forgets the narrowing.

**Fix:** read the closure body's `$this` calls against the bound type when
deciding what an immediately invoked callable invalidates. `// SKIP` line in
`tests/phpstan_nsrt/param-closure-this.php`.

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

### B955. `DateTime::modify()` on a subclass gives the parent class

**Impact: Low · Complexity: Low-Medium**

```php
class MyDate extends DateTime {}

/** @template T of DateTime|DateTimeImmutable @param T $d */
function f(MyDate $date, $d) {
    $date->modify('+1 day');   // DateTime, should be MyDate
    $d->modify('+1 day');      // DateTime|DateTimeImmutable, should be T
}
```

The stub documents `@return static|false` over a native `DateTime` (or
`DateTimeImmutable`) return, and the call reads as the native class. A user
method declared the same way returns the subclass, so the difference lies
in how the stub's `modify()` is loaded; it is one of the methods tagged with
a benevolent return type.

**Fix:** read the stub's `modify()` the way a user method declared like it
is read, so the docblock's `static` survives. PHPStan `nsrt/bug-6609-83.php`
(2 assertions).

## Narrowing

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
on `mixed` produce it. The joins and unions that let `mixed` absorb a sibling
must not let `mixed~null` absorb `null`: past `if ($x !== null) { … }` the
two paths join to `mixed` again. `// SKIP` lines in
`tests/phpstan_nsrt/array-is-list-type-specifying.php`,
`assert-docblock.php`, `equal-narrow.php`, `count-type.php`, `bug-3993.php`,
and the `mixed~null` lines of `bug-12393.php` and `bug-12393b.php`, where a
`mixed` checked against `null` and written to a `?array` property keeps the
`null`.

## Array types

### B951. A value written into an array in a nested loop keeps only its base type

**Impact: Low · Complexity: Medium**

```php
foreach ($groups as $group) {
    $counts = [];
    foreach ($group as $key) {
        $counts[$key] = ($counts[$key] ?? 0) + 1;
    }
    $counts; // array<string, int>, should be array<string, int<1, max>>
}
```

A loop widens what grows from one pass to the next by comparing the entries
of its passes, and keeps every literal that stays put, which takes three
walks of its body (`widen_grown_locals`). A loop nested in another is walked
fewer times (`clamp_iterations_for_depth`), and so is a callback that may
run any number of times, so a value written into an array there is widened
to its base type as it is written, constants aside (`loop_written_value`).
The same loop at the top level gives `array<string, int<1, max>>`.

**Fix:** let such a body see a value grow without the third walk, or make
the walks cheap enough to give it one, and drop the write-time widening.
Cases: PHPStan `nsrt/shopware-connection-profiler.php` (3).

### B952. A side effect in an array write's key is lost

**Impact: Low · Complexity: Medium**

```php
$i = 0;
$arr[$i++] = 'a';
$i; // 0, should be 1
```

The keys of an array write are resolved for the key they name but never
walked, so an increment, an assignment or a by-reference call inside one
does not happen. In a loop every pass then writes the same key:
`foreach ($ints as $x) { $arr[$i++] = 'baz'; }` on `['foo', 'bar']` leaves
`array{'foo'|'baz', 'bar'}`, although any number of keys may have been
written.

**Fix:** walk each key expression of an array write for its side effects,
once the key it names has been read. Cases: PHPStan
`nsrt/array-keys-branches.php` (`$anotherArrayAppendedInForeach`).

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B771. `@phpstan-self-out` is not applied to `$this`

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

/** @template T of object @extends Foo<T> */
class Bar extends Foo {
    function f(): void {
        $this->add(A::class);
        $this;   // Bar, should be $this(Bar<T>)&static(Bar<A&T>)
    }
}
```

A call on a variable re-types it with the self-out type, but a call on
`$this` inside the class leaves `$this` as it was. PHPStan keeps the
late-bound `$this` beside the new type, which is why `$this->getT()` still
gives `T` after the call; replacing `$this` with the self-out type outright
would lose that, and PHPantom has no late-bound `$this` to keep (B932).

**Fix:** intersect `$this` with the self-out type once `$this` stays late
bound. `// SKIP` lines in `tests/phpstan_nsrt/bug-12575.php`.

### B871. Narrowing a template-typed value drops the template

**Impact: Low · Complexity: Low-Medium**

```php
/** @template T of int|null @param T $b */
function a(?int $b) {
    if ($b === null) { $b; }   // null, should be T of null
}

/** @template T of EntityInterface @param T $o */
function b(object $o) {
    if ($o instanceof UpdatableInterface) { $o; }   // UpdatableInterface, should be UpdatableInterface&T
    $o;                                             // UpdatableInterface|T, should be T
}
```

A check that keeps part of a template's bound keeps that part without the
template, and a class the bound does not name replaces the template instead
of joining it, which then leaves the class beside `T` once the branches join.

**Fix:** narrow the template's bound and keep the template around what is
left. `// SKIP` lines in `tests/phpstan_nsrt/bug-6591.php`; also PHPStan
`nsrt/bug-12989.php`.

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

### B875. A callee template bound from an enclosing template turns into the enclosing template's bound

**Impact: Low · Complexity: Low-Medium**

```php
/**
 * @template T of AbstractA
 * @param class-string<T> $class
 * @return T
 */
function make(string $class) {}

/**
 * @template T of AbstractA|AbstractB
 * @param class-string<T> $class
 */
function f(string $class) {
    if (is_subclass_of($class, AbstractA::class)) {
        make($class);   // AbstractA, should be T of AbstractA
    }
}
```

An argument typed by the enclosing template should bind the callee's
template to that template, but the call's result reads as the enclosing
template's bound instead.

**Fix:** bind the callee's template to the enclosing template itself, as a
value typed by it is read everywhere else. `// SKIP` lines in
`tests/phpstan_nsrt/bug-7987.php`.

### B954. A `static<…>` return called on `$this` is shown as the plain class

**Impact: Low · Complexity: Medium**

```php
/**
 * @template T
 * @template U
 */
class FooImpl {
    /** @return static<U, T> */
    public function flip() {}

    function f(): void {
        $this->flip();   // FooImpl<U, T>, should be static(FooImpl<U, T>)
    }
}
```

A bare `@return static` called on `$this` stays late bound (`static(Foo)`),
but one with type arguments resolves to the plain generic class, because the
late-bound form carries a class name and no arguments.

**Fix:** let the late-bound type carry the class's type arguments. `// SKIP`
lines in `tests/phpstan_nsrt/generic-static.php`.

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

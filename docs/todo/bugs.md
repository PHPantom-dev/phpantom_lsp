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

### B1117. A conditional return on `class-string` gives the class for a `Foo::class` argument

**Impact: Medium · Complexity: Low**

```php
/** @return ($c is class-string ? int : string) */
function pick(string|int $c) {}

pick(Foo::class);   // `Foo`, should be `int`
```

The condition is read as if it were `class-string<T>` binding a template,
so the call answers with the class the argument names instead of
evaluating the conditional. A plain `pick(1)` gives `string` as it should.
Found by mir's `conditional_return_class_string_subject.phpt`
(`tests/mir/generics/`).

## Standard-library return types

### B1132. `count_chars()` does not take its return type from the mode

**Impact: Low · Complexity: Low**

`count_chars($s, 3)` and mode 4 return a `string`; modes 0 to 2 (the
default is 0) return `array<int, int>`. Every call gives
`array<int>|string`. A literal mode should pick one. Found by mir's
`count_chars_narrows_by_literal_mode.phpt`.

## Narrowing

### B1113. An assertion on `$this` is not intersected with the receiver

**Impact: Medium · Complexity: Low-Medium**

```php
interface ManyToMany {}
abstract class Mapping {
    /** @phpstan-assert-if-true ManyToMany $this */
    public function isManyToMany(): bool {}
}

function f(Mapping $m, ManyToOne|Other $u): void {
    if ($m->isManyToMany()) { $m; }   // `Mapping|ManyToMany`, should be `Mapping&ManyToMany`
    if ($u->isOwningSide()) { $u; }   // `Inverse`, should be `ManyToOne`
}
```

An `@phpstan-assert-if-true … $this` naming an interface unrelated to the
receiver's class gives a union of the two instead of their intersection.
On a union receiver whose members each declare their own assertion, one
member's assertion is applied to the whole union; each member should
take its own (`ManyToOne`'s says `Owning`, which it is, and `Other`'s
names a final class it cannot be, so only `ManyToOne` is left). Found by
mir's `assert_if_true_this_intersects_receiver.phpt` and
`assert_if_true_this_on_union_receiver.phpt` (`tests/mir/flow/`).

### B1114. `instanceof` drops part of a subject an earlier check narrowed

**Impact: Medium · Complexity: Low-Medium**

```php
/** @param Box<int> $x */
function f($x): void {
    if ($x instanceof Quacks) {
        if ($x instanceof SubBox) { $x; }   // `SubBox`, should be `Quacks&SubBox`
    }
}
```

Narrowing an intersection keeps only the class just checked, and an `||`
of two `instanceof` checks on a union, an intersection or a generic
subject loses one disjunct: `Box<int>` checked against `SubBox || Other`
gives `SubBox|Box<int>` without the `&Other`, and `(Ext&Other)|Ext`
checked against `Sub || Other` gives `Ext&Other` without the `Sub`. Found
by three mir cases in `tests/mir/flow/` and `tests/mir/generics/`.

### B1120. A `match (true)` arm listing several conditions narrows to `never`

**Impact: Medium · Complexity: Low**

```php
match (true) {
    is_int($x), is_string($x) => (function () use ($x) {
        $x;   // `never`, should be `int|string`
    })(),
    default => null,
};
```

An arm with more than one condition should narrow by their union (any of
them may have matched); it narrows by all of them at once. Found by mir's
three `match_true_comma_*.phpt` (`tests/mir/generics/`).

### B1123. A call through a closure, a dynamic name or a static method keeps property narrowing it could change

**Impact: Low-Medium · Complexity: Medium**

```php
$this->state = 'set';
$fn($h);                  // an unknown closure
$this->state;             // `'set'`, should be `string|null`

Box::$value = 'set';
Box::reset();             // a static method that may set `Box::$value = null`
Box::$value;              // `'set'`, should be `'set'|null`
```

A void method on `$this` drops what was narrowed about `$this`'s
properties, but a call through a closure variable, an arrow function that
writes a captured object's property, a method called by a dynamic name,
and a static method that writes a static property all leave the narrowing
in place. Found by mir's `property_narrowing_invalidation/` cases.

### B1127. An assertion about an array key makes the array `never`

**Impact: Medium · Complexity: Medium**

```php
/** @psalm-assert-if-true string $config['status'] */
function hasStatus(array $config): bool {}

/** @param array{status?: string} $c */
function f(array $c): void {
    if (hasStatus($c)) { $c; }   // `never`, should be `array{status: string}`
}
```

An `@psalm-assert`, `-assert-if-true` or `-assert-if-false` whose target
is an array element (`$arr['k']`, `$arr['a']['b']`) wipes out the whole
argument instead of narrowing that key, for function, method and static
calls alike. Found by six mir cases in `tests/mir/type_check_mismatch/`.

### B1128. `!array_key_exists()` drops a shape in which the key is optional

**Impact: Medium · Complexity: Low**

```php
/** @param array{a?: int, type: string}|array{type: string, b: string} $arr */
function f(array $arr): void {
    if (!array_key_exists('a', $arr)) {
        $arr;   // `array{type: string, b: string}`, should be `array{type: string}|array{type: string, b: string}`
    }
}
```

A shape whose key is optional can lack it, so it should stay, without the
key. Found by mir's `array_key_exists_false_branch_narrows_union.phpt`.

### B1129. A check on a key of an array property does not narrow the property

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @var array{name?: string} */
public array $data;

if (!empty($this->data['name'])) {
    $this->data;   // `array{name?: string}`, should be `array{name: non-falsy-string}`
}
```

`isset()`, `empty()` and `array_key_exists()` on a key of a local array
narrow the array; on a property's or static property's array they do not.
Found by mir's two `isset_empty_array_key_exists_shape_key_on_*_base.phpt`.

### B1130. `method_exists()` and `property_exists()` do not narrow their subject

**Impact: Low · Complexity: Low**

```php
function f(mixed $x, int|Foo $y): void {
    if (method_exists($x, 'bar')) { $x; }    // `mixed`, should be `object|string`
    if (!method_exists($y, 'bar')) { $y; }   // `int|Foo`, should be `Foo`
}
```

Both accept only an object or a class name (anything else is a
`TypeError`), so a call that returns proves the subject is one: `mixed`
becomes `object|string` and a `scalar` becomes `string`. Found by five mir
cases in `tests/mir/type_check_mismatch/`.

## Array types

### B1115. A ternary between shapes holding an `int` and a `float` keeps only the `float`

**Impact: Medium · Complexity: Low**

```php
$a = $b ? ['v' => 1] : ['v' => $f];   // `array{v: float}`, should be `array{v: 1}|array{v: float}`
```

Merging the two shapes folds the `int` value into the `float` one as if
an `int` were a `float`. PHPStan keeps both. Found by mir's
`covered_arrays_fold_in_unions.phpt` (`tests/mir/flow/`).

### B1116. A variable a loop wraps in an array on every pass stalls analysis or loses depth

**Impact: Medium · Complexity: Medium**

```php
$s = 0;
foreach ($xs as $x) { $s = [$s];
    foreach ($xs as $x) { $s = [$s];
        foreach ($xs as $x) { $s = [$s];
            foreach ($xs as $x) { $s = [$s];
                foreach ($xs as $x) { if (rand(0, 1)) { break; } $s = [$s]; }
}}}}
```

With every level of a loop nest wrapping the variable, analysis time
explodes with the depth: on a debug build, `analyze` takes 0.2s at four
levels, 6.8s at five and more than two minutes at six. A single loop, or
nested loops that wrap only in the innermost one, settle on a recursive
type quickly. Separately, a loop that wraps the variable in one of two
different arrays (`if ($x) { $s = [$s]; continue; } $s = ['k' => $s];`)
stops after a few passes with the depth those passes reached, which leaves
out deeper values the loop can build; it should end on a recursive or a
widened type. Found by mir's `recursive_shape_in_nested_loops_widens.phpt`
and `loop_continue_states_reset_each_pass.phpt` (`tests/mir/flow/`); the
stalling functions are skipped there.

### B1131. A `null`, `true` or float array key is not cast to the key PHP stores

**Impact: Low · Complexity: Low**

```php
$arr = [];
$arr[null] = 1;                        // `non-empty-array<string, 1>`, should be `array{'': 1}`
[true => $v] = [1 => 'x', 0 => 'y'];   // nothing, should be `'x'`
```

PHP stores `null` as `''`, a bool as `0` or `1` and a float as its
truncated int. A write or a destructuring with such a key should use the
key PHP stores; a `bool` key gives `0|1`. Found by mir's
`destructure_bool_float_null_key.phpt` and
`array_key_bool_float_null_coercion.phpt`.

## Enums

No outstanding items.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B1119. A template is confused with a parent's template or a class of the same name

**Impact: Medium · Complexity: Medium**

```php
/** @template T */
class Box implements Iterator { /** @return T */ public function current(): mixed {} /* … */ }

/**
 * @template T
 * @extends Box<int>
 */
class Wrapper extends Box {}

/** @param Wrapper<string> $w */
function f(Wrapper $w): void {
    foreach ($w as $v) { $v; }   // `string`, should be `int`
}
```

`Box::current()`'s `T` is `Box`'s template, bound to `int` by the
`@extends`; it is read as `Wrapper`'s `T`. Likewise a native return type
naming a class `T` declared beside a class with a template `T`
(`public function make(): T`) is substituted as the template. Templates
need to be identified by their declaring class, not by name. Found by
mir's `foreach_template_binding_collision_by_owner.phpt` and
`known_limitation_native_return_type_collides_with_template_name.phpt`.

### B1121. A `@param-out` naming a template or `static` is not substituted

**Impact: Medium · Complexity: Low-Medium**

```php
/**
 * @template T
 * @param T $in
 * @param-out T $out
 */
function copy($in, mixed &$out): void {}

copy(42, $result);
$result;   // nothing, should be `int`
```

A `@param-out` type that names the function's or method's own template,
the class template of the receiver or of a static factory, or `static`
reaches the caller unsubstituted: the variable gets no type, or `static`.
Found by six mir cases in `tests/mir/param_out/`.

## Framework names in strings

No outstanding items.

## Name resolution

### B1133. A real class shipped inside a stub package is not found

**Impact: Low · Complexity: Low**

`jetbrains/phpstorm-stubs` is recognised as a stub package, so its
declarations describe PHP itself. It also ships one ordinary class,
`JetBrains\PHPStormStub\PhpStormStubsMap`, which Composer loads through
its `files` autoload. That class is reported as not found
(`unknown_class`, then `unresolved_member_access` on its constants), as in
PHPStan's `tests/PHPStan/Reflection/ReflectionProviderGoldenTest.php`.
A run can still find it by accident when an unrelated lookup parses its
file first, so the result depends on what else was analysed. A class a stub package's Composer autoload
declares should be indexed as ordinary vendor code.

## Code actions

No outstanding items.

## Miscellaneous

### B1122. A by-reference argument through a first-class callable or an invokable object is not written back

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param-out int $n */
function nextId(mixed &$n): void {}

$gen = nextId(...);
$gen($id);
$id;   // nothing, should be `int`
```

A call through a first-class callable (of a function, a method or a
static method) or through an object's `__invoke()` does not write the
callee's by-reference parameters back to the caller's variables. Found by
four mir cases in `tests/mir/param_out/`.

### B1124. `@psalm-self-out` does not retype a property receiver

**Impact: Low-Medium · Complexity: Low-Medium**

```php
$h->factory->prepare();   // `@psalm-self-out ReadyFactory`
$h->factory;              // `Container`, should be `ReadyFactory`
```

A self-out applies to a variable receiver but not to a property, a chain
of properties, a static property or a nullsafe property receiver. Found by
mir's four `*_receiver_retypes_property.phpt` (`tests/mir/self_out/`).

### B1125. `@psalm-self-out` on `$this` is not applied through `parent::` or `static::`, and intersects instead of replacing

**Impact: Low · Complexity: Low-Medium**

```php
class Child extends Base {
    public function setup(): void {
        parent::init();   // `@psalm-self-out Ready`
        $this;            // `$this(Child)`, should be `Ready`
    }
}
```

A self-out reached through `parent::` or `static::` leaves `$this`
unchanged, and one reached through `$this->m()` intersects the new type
with the old (`$this(MaybeString)&ReadyString`) where a variable receiver
is replaced, as PHPStan and Psalm do. Found by four mir cases in
`tests/mir/self_out/`.

### B1126. Nested `for` loops take time exponential in their depth

**Impact: Medium · Complexity: Medium**

```php
for ($i0 = 0; $i0 < 10; $i0++) {
    for ($i1 = 0; $i1 < 10; $i1++) {
        // … one more level each time
    }
}
```

Each extra level of nested `for` loops with their own counters roughly
doubles the time: on a debug build, `analyze` takes 0.5s at five levels
and 2.1s at seven, and hovering a variable after a ten-level nest that
also reassigns it takes over two minutes. The same nest written with
`foreach` stays under 0.4s. Something in the `for` handling (the
increment or the condition, re-walked on every pass of every enclosing
loop) re-runs the inner loops' passes. Found by mir's
`deeply_nested_stable_loops_converge.phpt` (`tests/mir/flow/`), whose
`for` function is skipped.

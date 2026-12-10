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

### B971. mago-names recurses once per operator of a long operator chain

**Impact: Low-Medium · Complexity: Medium (upstream in mago)**

```php
<?php return 'a' . 'a' . 'a' /* … 75,000 operands … */;
```

mago's parser builds a left-associative chain in a loop, so nothing bounds
how deep its left spine nests, but mago-syntax's generated walker visits a
`Binary` by recursing into its `lhs`: one stack frame per operator, and the
same per link of a fluent chain through a `MethodCall`'s `object`.
`NameResolver::resolve` uses that walker on every file. `ast_index_update_from`
(`src/parser/index_update.rs`) runs it on each parse, and about 35 other
modules, mostly framework scanners, run it again on the files they read
(`with_parsed` in `src/virtual_members/laravel/aliases.rs` is where a Laravel
project's `config/app.php` overflows first). PHPantom's own `Walker` impls
already loop over an operator chain's left spine (`src/ast_walk.rs`), so for
operator chains this is the only recursion that is left.

A release build spends 144 bytes per operator on x86_64 Linux, so `analyze`
aborts with a stack overflow between 50,000 and 75,000 operands, in a plain
project and a Laravel one alike. A debug build spends 384 bytes, so the
20,000-operand chains in `tests/integration/crash_sandbox.rs` take about
7.3 MiB of the 8 MiB stack: on x86_64 Linux the two
`generated_length_operator_chains_do_not_overflow*` tests pass on 7.5 MiB and
overflow on 7 MiB. Larger frames on Apple Silicon push them over, and the
`_framework_scanners` variant overflows in a debug run on macOS (reported on
#610, where the release suite passes).

**Fix:** walk a `Binary`'s left spine, and a member chain's receivers, in a
loop in mago-syntax's walker, keeping the order the recursive walk calls its
hooks in. Merged upstream in
[carthage-software/mago#3089](https://github.com/carthage-software/mago/pull/3089),
after 1.65.1, so it waits on the next release; bump once a release with it
is pinned. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

## Type comparison

No outstanding items.

## Conditional return types

### B1043. A conditional return on a template parameter keeps the tested type in its other branch

**Impact: Low-Medium · Complexity: Low**

```php
/**
 * @template T
 * @param T $result
 * @return ($result is false ? never : T)
 */
function throwOnFailure($result) {}

/** @param stdClass|false $v */
throwOnFailure($v);  // stdClass|false; should be stdClass
```

When the argument can be both, PHPStan splits it: the branch for `false`
gets the `false` half, and the other branch gets `T` bound to what is left.
PHPantom binds `T` to the whole argument in the other branch, so a
throw-on-failure wrapper never removes `false` or `null`. PHPStan's
`conditional-type-for-parameter-template.php` (`tests/phpstan_nsrt/`) is
skipped for this.

## Standard-library return types

### B1028. `max()` and `min()` read a spread literal after other arguments as one array argument

**Impact: Low · Complexity: Low**

```php
max(1, 2, ...[3, 4]);   // int|array{3, 4}; should be 1|2|3|4
min(...[1, 2, 3]);      // 1, correct: a spread on its own is unpacked
```

When the spread follows positional arguments, the min/max provider takes the
spread array as one more value instead of its entries, so an array type joins
the result. Unpack a spread literal into the argument list before comparing,
whatever its position. Psalm's `maxUnpackArrayWithNonInt`
(`tests/psalm_assertions/function_call.php`) is skipped for this.

### B1040. `array_map()` over arrays of different lengths does not pad the shorter ones with `null`

**Impact: Low · Complexity: Low**

```php
array_map(fn ($a, $b) => $b, [1, 2], [3]);  // $b is 3; should be 3|null
array_map(fn ($a, $b) => $b ?? 1, [1, 2], [3]); // list<3>; should be list<1|3>
```

With several arrays, `array_map()` runs as many times as the longest one has
entries and passes `null` for the arrays that have run out. The callback's
parameters and the result only take the arrays' own value types. PHPStan's
`bug-13217.php` (`tests/phpstan_nsrt/`) is skipped for this.

### B1046. Array functions on a parameter typed as an intersection with a template read the template, not the array

**Impact: Low · Complexity: Low**

```php
/**
 * @template T
 * @param T&array<string, int> $items
 * @param T&list<int> $list
 */
function f(array $items, array $list): void {
    usort($items, fn ($a, $b) => $a <=> $b);
    $items;              // T&array<string, int>; should be list<int>
    uasort($list, fn ($a, $b) => $a <=> $b);
    $list;               // T&list<int>; should be array<int, int>&T
    array_values($list); // list<mixed>; should be list<int>
    array_slice($list, 1); // array<int>; should be list<int>
}
```

The sorting functions that renumber the keys (`sort()`, `usort()`,
`shuffle()`) keep the template and the old keys, `uasort()` keeps the list
type although it reorders the keys, and `array_values()` and
`array_slice()` lose the value or key type. Each should work on the array
side of the intersection and keep the template only where the keys survive.
PHPStan's `bug-14631.php` and `bug-14633.php` (`tests/phpstan_nsrt/`) are
skipped for this.

### B1062. `get_parent_class()` and `get_called_class()` do not use the class's known parent

**Impact: Low · Complexity: Low**

```php
class A {}
final class B extends A {
    function f() {
        get_parent_class(static::class); // class-string|false; should be 'A'
        get_parent_class($this);         // class-string<B>|'A'; should be 'A'
    }
}
final class C {
    function f() {
        get_parent_class($this);         // class-string<C>|false; should be false
        get_called_class();              // class-string<static(C)>; should be 'C'
    }
}
```

The parent of a final class is known exactly, and for one that is not final
it is the parent or one of its subclasses. Today the class-string argument
is not read at all, and the object argument's own class leaks into the
result. PHPStan's `bug-14951.php` (`tests/phpstan_nsrt/`) is skipped for
this.

### B1068. SPL's recursive iterator wrappers do not carry their inner iterator's key and value types

**Impact: Low · Complexity: Low**

```php
/** @var RecursiveArrayIterator<int, string> $it */
$caching = new RecursiveCachingIterator($it);
$caching->current();    // mixed; should be string
$caching->getChildren(); // ?RecursiveCachingIterator; should be RecursiveCachingIterator<int, string, …>
```

`RecursiveCachingIterator`, `ParentIterator` and `RecursiveRegexIterator`
take their key and value types from the iterator they wrap, as their
non-recursive parents already do, and `getChildren()` returns the same
wrapper. A stub patch for the three. PHPStan's `recursive-iterators.php`
(`tests/phpstan_nsrt/`) is skipped for this.

## Narrowing

### B1037. Several `@phpstan-assert-if-true` tags on one parameter are not combined

**Impact: Low · Complexity: Low**

```php
/**
 * @phpstan-assert-if-true !null $value
 * @phpstan-assert-if-true !false $value
 */
function isPresent(mixed $value): bool {}
/**
 * @phpstan-assert-if-true int $value
 * @phpstan-assert-if-true positive-int|string $value
 */
function isPositiveInt(mixed $value): bool {}

/** @param int|string|false|null $v */
if (isPresent($v)) { $v; }     // int|string|false; should be int|string
if (isPositiveInt($v)) { $v; } // never; should be int
```

A function or method can assert several things about one parameter, and the
true branch has to meet all of them. Today only one tag is applied, or the
two are combined into nothing. The false branch may keep the parameter's
whole type, which is sound. PHPStan's `assert-if-true-conjunction.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1047. `ReflectionEnum::isBacked()` does not narrow the reflection to a backed enum

**Impact: Low · Complexity: Low**

```php
/** @param class-string<UnitEnum> $class */
$r = new ReflectionEnum($class);
if ($r->isBacked()) {
    $r->getCase('A');   // ReflectionEnumUnitCase; should be ReflectionEnumBackedCase
    $r->getName();      // class-string<UnitEnum>; should be class-string<BackedEnum>
}
```

PHPStan's stub asserts `self<T&BackedEnum> $this` when `isBacked()` is true,
which the conditional returns of `getCases()` and `getCase()` then read. The
`ReflectionEnum` patch in `src/stub_patches/classes.rs` has the conditional
returns but not the assertion, and an assertion on `$this` has to narrow the
receiver. PHPStan's `bug-15165.php` (`tests/phpstan_nsrt/`) is skipped for
this.

### B1049. Narrowing of a writable property leaks into a closure that may run later

**Impact: Low-Medium · Complexity: Medium**

```php
if ($holder->value === null) {
    return 0;
}
$length = function () use ($holder): int {
    $holder->value;     // string; should be ?string
    return strlen($holder->value);
};
$holder->value = null;
```

A closure captures the object, not the property's value, so by the time it
runs the property may have been written again. Narrowing a writable property
(through `use`, `$this` or an arrow function) should not carry into a closure
that is not called on the spot; an immediately invoked closure and a readonly
property can keep it. PHPStan's `bug-15891.php` and `bug-13321.php`
(`tests/phpstan_nsrt/`) are skipped for this.

### B1051. A method call with a dynamic name does not forget narrowed properties

**Impact: Low · Complexity: Low**

```php
$this->counter = 0;
$this->{'increment'}();
$this->counter;         // 0; should be int

$method = 'compileSection';
$this->footer = [];
$this->{$method}();
$this->footer;          // array{}; should be array<string>
```

A call through a method name in braces or a variable may write any property
of the object, so the narrowed properties have to be forgotten, as they are
after a call whose name is written out. PHPStan's `bug-3831.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1053. Comparing `count()` with a union of integers does not narrow the array

**Impact: Low · Complexity: Low**

```php
/**
 * @param array{1}|array{1, 2}|array{1, 2, 3} $arr
 * @param list<int> $list
 * @param 1|2 $u
 */
if ($u < count($arr)) { $arr; }        // unchanged; should be array{1, 2}|array{1, 2, 3}
if (count($list) === $u) { $list; }    // list<int>; should be list{0: int, 1?: int}
```

A comparison of `count()` with a literal narrows the array, but with a union
of literals it does nothing. The narrowing should use the union's smallest or
largest member as the bound, whichever the operator needs, and for `===` the
union of the sizes. PHPStan's `integer-union-bounds.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1054. A property write through another variable holding the same object does not reach it

**Impact: Low-Medium · Complexity: Medium**

```php
$a->v = 1;
$c = $a;
$c->v = null;
$a->v;                  // 1; should be null

$a->v = 1;
$c = $a;
$c->reset();            // sets $this->v = null
$a->v;                  // 1; should be ?int
```

Objects are shared, so `$a` and `$c` name the same object and a write or a
call through one changes what the other reads. Narrowed properties are kept
per variable, so a write through an alias leaves the other variable's stale
value. After a write through one variable, the same property read through
any variable that may hold the same object has to be forgotten (or updated
when the alias is known). PHPStan's `object-alias-property-write.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1061. A closure passed to a call does not forget the `$this` properties it writes

**Impact: Low-Medium · Complexity: Low**

```php
$this->cb = [];
$this->runner->wrap(function (): void {
    $this->cb[] = 1;
});
$this->cb;              // array{}; should be list<int>
```

A callee may call the closure before it returns, so the properties the
closure writes have to be forgotten after the call (or widened by the
closure's writes), as they are after a call of a method of `$this`. A
callable parameter tagged `@param-later-invoked-callable` does not run
before the call returns. PHPStan's `bug-14888.php` (`tests/phpstan_nsrt/`)
is skipped for this.

### B1063. Narrowing one variable destructured from a tagged union does not narrow the others

**Impact: Medium · Complexity: Medium**

```php
/** @param array{kind: 'int', payload: int}|array{kind: 'string', payload: string} $m */
['kind' => $kind, 'payload' => $payload] = $m;
if ($kind === 'int') {
    $payload;           // int|string; should be int
}

/** @param list<array{'a', int}|array{'b', string}> $pairs */
foreach ($pairs as [$tag, $value]) {
    if ($tag === 'a') { $value; }   // int|string; should be int
}
```

Checking `$m['kind']` narrows `$m['payload']`, but once the entries are in
separate variables, by destructuring or a `foreach` value pattern, they are
no longer tied. The destructured variables need to remember which union
member they came from, so a check on one narrows the rest (`match` arms
too). PHPStan's `bug-15893.php` and `foreach-destructure-tagged-union.php`
(`tests/phpstan_nsrt/`) are skipped for this. B1050 is the same problem for
two entries of one shape.

### B1071. A call that resizes its receiver or rewrites its argument keeps the result remembered before it

**Impact: Low · Complexity: Low-Medium**

```php
/** @param SplFixedArray<int> $a */
if ($a->getSize() === 3) {
    $a->setSize(4);
    $a->getSize();              // 3; should be int
}
/** @param list<int> $items */
if (array_unshift($items, 1) === 3) {
    array_unshift($items, 1);   // 3; should be int<1, max>
}
```

A remembered call result is now forgotten by the filesystem writes, the
setters of global state and a method returning `$this`, but not by a method
that changes its receiver while returning something else
(`SplFixedArray::setSize()`), nor by a repeat of a call that writes its own
by-reference argument. PHPStan's `side-effects-receiver.php` and
`side-effects-reads-written-arguments.php` (`tests/phpstan_nsrt/`) are
skipped partly for this.

### B1072. A remembered method result is forgotten by a call that writes only to its arguments

**Impact: Low · Complexity: Low-Medium**

```php
if ($property->getName() === 'x') {
    $property->setRawValue($bar, 2);
    $property->getName();       // string; should be 'x'
}
```

`ReflectionProperty::setRawValue()` writes to the object it is given, not to
the reflection, so what the reflection's own methods returned still holds.
The call forgets every remembered result on its receiver anyway, also when
written as `parent::setRawValue()` in a subclass. PHPStan's
`side-effects-receiver.php` (`tests/phpstan_nsrt/`) is skipped partly for
this.

### B1073. Comparing `end()` or `reset()` with a value is not remembered

**Impact: Low · Complexity: Low**

```php
/** @param non-empty-list<non-empty-string> $items */
if (end($items) === 'x') {
    end($items);                // non-empty-string; should be 'x'
}
```

`end()` and `reset()` move the array's pointer to the same element every
time, so a repeated call returns what the compared one did. Today the
comparison is not remembered for them, as it rightly is not for `next()`
and `prev()`. PHPStan's `side-effects-reads-written-arguments.php`
(`tests/phpstan_nsrt/`) is skipped partly for this.

## Array types

### B1039. A variable written in a loop through destructuring or a reference stops widening

**Impact: Low · Complexity: Low**

```php
$xn = 1;
while (rand(0, 1)) {
    [$xn] = [$xn + 1];
}
$xn;              // 1|2|3; should be int

$xn = 1;
$ref = &$xn;
while (rand(0, 1)) {
    $ref = $xn + 1;
}
$xn;              // 1|2|3|4; should be int
```

A loop that writes a variable with a plain assignment widens it until it
stops changing. Writes through list destructuring or a reference only get
the few passes the walker makes, so the result lists the values those
passes saw. PHPStan's `loop-generalize-written-variables.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1041. A variable put into an array by reference loses its other reference

**Impact: Low · Complexity: Low**

```php
$x = 0;
$y = &$x;
$a = [&$y];
$x = 5;
$y;               // 0; should be 5
$a;               // array{0}; should be array{5}

$x = 0;
$a = [&$x];
$b = ['k' => &$x];
$x = 5;
$a;               // array{0}; should be array{5}
```

Binding a variable into an array entry by reference drops a reference it
already had, to another variable or to another entry, so a write through
one of them misses the rest. PHPStan's `bug-15246.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1042. A heredoc or nowdoc array key is not the string it spells

**Impact: Low · Complexity: Low**

```php
if (is_array($m['test']) && $m['test']) {
    $m[<<<'NOWDOC'
        test
        NOWDOC];  // mixed; should be non-empty-array
}
```

A key written as a heredoc or nowdoc without interpolation names the same
entry as the quoted string, but it is read as an unknown key, so the
narrowing on `$m['test']` does not reach it. PHPStan's `bug-15060.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1044. A write to an unknown key is not seen by a read of a known one, and the other way round

**Impact: Low-Medium · Complexity: Medium**

```php
/** @var array<string, string> $a */
$a["x"] = 1;
$a[str_repeat("x", rand(1, 3))] = "c";
$a["x"];          // 1; should be 'c'|1

/** @var array<string, int|string> $i */
$k = uniqid();
$i[$k] = 1;
$i["x"] = "b";
$i[$k];           // 1; should be 1|'b'
```

A key whose value is not known may be any key of its type, including one
the array already tracks. A write through it has to widen the tracked
entries it may hit, and a read through it has to include the tracked
entries written since. Psalm's `unknownKeyAssignmentForgetsTheOffsetsItMayBe`
(`tests/psalm_assertions/array_assignment.php`) is skipped for this.

### B1048. A by-reference entry after a spread in an array literal is not tied to its variable

**Impact: Low · Complexity: Low**

```php
$list = [10, 20];
$a = [...$list, &$x];
$x = 5;
$a;                     // non-empty-array<int, int>; should be array{10, 20, 5}
$a[2] = 'foo';
$x;                     // int; should be 'foo'
```

A `&$x` entry before any spread is tied to `$x`, but after a spread its
position is not worked out, so neither a write to `$x` nor one to the entry
reaches the other. With a spread of a known size the entry's key is known;
with one of unknown or varying size, the entry may be at several keys.
PHPStan's `bug-15247.php` and `bug-15247-php81.php` (`tests/phpstan_nsrt/`)
are skipped for this.

### B1050. A union of shapes that differ at two keys is merged into one shape

**Impact: Low-Medium · Complexity: Low**

```php
/** @param array{Foo, true}|array{Foo|null, false} $r */
$r;                     // array{Foo|null, bool}; should stay as declared
[$foo, $ok] = $r;
if ($ok) { $foo; }      // ?Foo; should be Foo

$r = $conn->transaction(function () use ($a, $b): array {  // @return TReturn
    if ($a === null) { return [null, false]; }
    if ($b !== null) { return [$b, false]; }
    return [$a, true];
});
$r;                     // list{null, false}|list{?Foo, true}; should be
                        // array{null, false}|array{Foo, false}|array{Foo, true}
```

Merging two shapes into one is only exact when they differ at a single key.
Differing at two, the merged shape loses which values go together, so a
check on one entry can no longer narrow the other. When the union binds a
template from a closure's return, the merge comes out wrong: the `[$b,
false]` return disappears. PHPStan's `bug-15964.php` (`tests/phpstan_nsrt/`)
is skipped for this.

### B1056. An array literal's key is read before its value is evaluated

**Impact: Low · Complexity: Low**

```php
$j = 0;
[$j => $j++];           // array{0: 0}; should be array{1: 0}
$k = 'a';
[$k => ($k = 'b')];     // array{a: 'b'}; should be array{b: 'b'}
```

PHP reads a plain variable used as a key after it has evaluated the entry's
value, so a value that writes the variable changes the key. PHPStan's
`array-literal-plain-variable-key.php` (`tests/phpstan_nsrt/`) is skipped for
this.

### B1057. A shape is assumed to have its keys in the order they are written

**Impact: Low · Complexity: Medium**

```php
/** @param array{a: int, b: string} $p */
array_key_first($p);    // 'a'; should be 'a'|'b'
array_pop($p);          // string; should be int|string

$u = $b ? [1 => 'a', 0 => 'b'] : [0 => 'b', 1 => 'a'];
array_values($u);       // array{'a', 'b'}; should be array{'a'|'b', 'a'|'b'}
implode(',', $u);       // 'a,b'; should be 'a,b'|'b,a'
```

A PHPDoc shape says which keys an array has, not in which order, and a
union of two literal arrays with the same keys in different orders is
merged as if the order were the first one's. Functions that depend on the
order (`array_key_first()`, `array_pop()`, `array_values()`, `array_slice()`,
`array_reverse()`, `array_column()`, `implode()`, `array_combine()`, spreads
and the rest) then give one order's answer. A shape needs to know whether
its order is known: literal arrays and values built by appending know it,
PHPDoc shapes and merges of different orders do not. PHPStan's
`array-shape-key-order.php` (`tests/phpstan_nsrt/`) is skipped for this.

### B1064. Ruling out a literal key does not remove it from a generic array's key type

**Impact: Low · Complexity: Low**

```php
/** @var array<0|string, mixed> $a */
if (!array_key_exists(0, $a)) {
    $a;                 // array<0|string, mixed>; should be array<string, mixed>
}
/** @var array<0|1, mixed> $l */
unset($l[0]);
$l;                     // array<0|1, mixed>; should be array<1, mixed>
```

When a check or an `unset()` removes a literal key the array's key type
names, the key type should lose that literal. PHPStan's `bug-9461.php` and
`array-offset-unset.php` (`tests/phpstan_nsrt/`) are skipped for this.

### B1069. A value nested into itself in a loop is cut off after a few levels

**Impact: Low · Complexity: High**

```php
$node = null;
foreach ($values as $v) {
    $node = ['value' => $v, 'next' => $node];
}
$node;    // null|array{value: int, next: null|array{value: int, next: null}};
          // should be a recursive type
```

The loop is walked until the type stops changing, but a value that holds
the previous pass's value never stops changing, so the walk ends with a
type that nests as deep as the passes it made and claims the innermost
level is `null`. That is wrong for longer runs. PHPStan gives these a
recursive type (`__recursive<…>`). PHPStan's `recursive-loop-types.php`
(`tests/phpstan_nsrt/`) is skipped for this.

## Laravel

### B1032. `#[Table(name: 'x')]` with a named argument is ignored

**Impact: Low-Medium · Complexity: Low**

```php
#[Table(name: 'event_records')]
class Event extends Model {}   // table read as `events`, not `event_records`
```

`extract_laravel_model_string_attribute`
(`src/virtual_members/laravel/model_extraction/attributes.rs`) reads the
attribute's first argument as text and needs it to start with a quote, so a
named argument never matches and the table name falls back to the
convention. The same applies to `#[Connection(name: …)]`. Read the argument
by name (`name`) or position.

### B1033. `rememberToken()` adds a non-nullable column

**Impact: Low · Complexity: Low**

```php
$table->rememberToken();   // remember_token read as string; should be ?string
```

Laravel's `Blueprint::rememberToken()` is `string('remember_token', 100)->nullable()`,
but the migration reader (`src/virtual_members/laravel/database_schema/migrations.rs`)
only makes the column nullable when the chain says so.

### B1034. `numericMorphs()` and `ulidMorphs()` add one column named after the prefix

**Impact: Low · Complexity: Low**

```php
$table->ulidMorphs('taggable');   // adds `taggable`; should add taggable_type and taggable_id
```

The migration reader handles `morphs` and `uuidMorphs` (and their nullable
forms) by adding `{name}_type` and `{name}_id`, but `numericMorphs`,
`ulidMorphs` and their nullable forms fall through to the generic column
branch, which adds a single `MIXED` column named after the argument. Add
them beside `uuidMorphs`, with `BIGINT` and `CHAR(26)` ids.

## Blade

No outstanding items.

## Templates

### B1052. A closure argument for a union of callable types takes its parameter type from the first member only

**Impact: Low · Complexity: Low**

```php
/** @param callable(int): void|callable(int, string): void $cb */
function shortestFirst($cb): void {}

shortestFirst(function ($a, $b) {
    $b;                 // no type; should be string
});
```

Each closure parameter should be typed from the members that have a
parameter at that position (unioned when several do), and an invokable
object in the union counts as its `__invoke()`. PHPStan's
`closure-passed-to-union-of-callables.php` and `callable-in-union.php`
(`tests/phpstan_nsrt/`) are skipped for this.

### B1055. A union of a template-typed value and a literal drops the literal

**Impact: Low-Medium · Complexity: Low**

```php
/**
 * @template TInt of int
 * @param TInt $i
 */
function test(int $i, bool $c): void {
    $c ? $i : 5;        // TInt; should be TInt|5
}
```

`TInt` may be bound to a type that does not include `5`, so the union has to
keep both members. The same happens with `bool` and
`float` bounds. PHPStan's `union-template-scalar-constant.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1065. A template is not inferred through a conditional parameter type

**Impact: Low · Complexity: Medium**

```php
/**
 * @template T
 * @param (T is int ? list<T> : T) $x
 * @return T
 */
function f($x) {}

f([1]);                 // list{1}; should be 1|array{1}
f('a');                 // string; should be 'a'
```

A parameter whose type is a conditional on a template has to bind the
template from whichever branch the argument fits, and can only bind it from
another parameter when that one comes first or later in the list.
PHPStan's `conditional-parameter-type-inference.php` (`tests/phpstan_nsrt/`)
is skipped for this.

### B1067. A partial application piped with `|>` is not resolved as the call it completes

**Impact: Low · Complexity: Low**

```php
/** @param list<string> $items */
$items |> array_filter(?, fn ($s) => $s !== '');   // array; should be array<int, string>
$items |> array_map(fn ($s) => strlen($s), ?);     // array; should be list<int>
$s |> Foo::twice(?, 3);                            // array{mixed, mixed}; should be array{string, string}
```

`$x |> f(?, …)` is `f($x, …)`, so the piped value should fill the
placeholder and the call be resolved as written, with callback parameter
types and templates bound. Today the built-ins' return-type providers and
the callee's templates do not see the piped value. PHPStan's
`partial-function-application-pipe.php` (`tests/phpstan_nsrt/`) is skipped
for this.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

### B1036. A static closure held in a variable can be rebound as far as the engine knows

**Impact: Low · Complexity: Medium**

```php
$fn = static fn() => 1;
$fn->bindTo($obj);                // (Closure(): int)|null; should be null
(static fn() => 1)->bindTo($obj); // null
```

Whether a closure is static, or keeps the object of the method it was made
from, is read off the expression `bindTo()` is called on (or that
`Closure::bind()` is handed). A closure type does not record it, so once the
closure is in a variable, a property or a return value, a binding that is
known to fail gets the closure-or-`null` of a binding that may fail. The
closure signature type would have to carry how the closure is bound.
Binding a static closure to `null`, which always succeeds, also gets the
`null`. PHPStan's `closure-static-type.php` and `bug-5009.php`
(`tests/phpstan_nsrt/`) are skipped for this.

### B1058. A bitwise operator on a string and a `mixed` operand gives `string`

**Impact: Low · Complexity: Low**

```php
/** @param mixed $m */
$s & $m;                // string; should be int|string
```

Bitwise operators give a string only when both operands are strings; when
one may be an integer the result may be an integer. PHPStan's
`bitwise-mixed.php` (`tests/phpstan_nsrt/`) is skipped for this.

### B1059. `@return static::CONST` is not resolved

**Impact: Low · Complexity: Low**

```php
class FooBar {
    const FOO_BAR = 'foo';
    /** @return static::FOO_BAR */
    public function test(): string {}
}
class BarBaz extends FooBar { const FOO_BAR = 'bar'; }

$foo->test();           // string; should be 'foo'
$bar->test();           // string; should be 'bar'
```

The tag falls back to the native return type. It should resolve the
constant on the receiver's class (the declaring class's value when the
constant or class is final). PHPStan's `bug-13828.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1060. Inside a closure called in a match arm, `$this` and `self::CASE` of an enum have no type

**Impact: Low · Complexity: Low**

```php
enum E {
    case A; case B;
    public function f(): int {
        return match ($this) {
            self::A => (function (): int {
                $this;      // no type; should be E::A
                self::A;    // no type; should be E::A
                return 1;
            })(),
            self::B => 2,
        };
    }
}
```

Hover gives nothing for either expression there, though both resolve
outside the closure. PHPStan's `bug-14478.php` (`tests/phpstan_nsrt/`) is
skipped for this.

### B1066. Code that jumps back with `goto` is not walked as a loop

**Impact: Low · Complexity: Medium**

```php
$i = 0;
start:
$i;                     // 0; should be int
if ($i < 10) {
    $i++;
    goto start;
}
```

A label that a later `goto` jumps back to is the head of a loop, so the
types at the label have to include what the jump brings back, the way a
`while` loop's head does. PHPStan's `goto-label-stabilization.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1070. A static variable's type misses some of its declarations and writes

**Impact: Low · Complexity: Low**

```php
static $x = 5;          // never written
$x;                     // no type; should be 5

foreach ($items as $item) {
    static $last = null;
    $last;              // no type; should be int|null
    $last = $item;
}

static $calls = 0;
$inc = function () use (&$calls) { $calls++; };
$calls;                 // 0; should be int

static $cache = [];
$cache[$key] = strlen($key);
$cache;                 // array (at the top of the body); should be array<string, int>
```

A static variable's type is gathered from the writes in the body, but one
that is never written or is declared inside a loop gets none, writes
through a closure's by-reference `use` or a reference are missed, and a
write with a variable key does not give the array its key and value types.
PHPStan's `static-variables-from-usages.php` (`tests/phpstan_nsrt/`) is
skipped for this.

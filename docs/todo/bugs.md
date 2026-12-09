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
hooks in. Neither mago 1.65.1 nor its main branch does yet. Fixed on
https://github.com/AJenbo/mago/tree/syntax-overflow, not yet sent upstream;
bump once a release with it is pinned. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

### B1017. A long fluent chain overflows computing the chain's span

**Impact: Low · Complexity: Medium (upstream in mago)**

```php
<?php function f($a) { return $a->b()->b() /* … 75,000 links … */; }
```

mago-syntax's `HasSpan` for a `MethodCall` (and the other member links) joins
`object.span()` with its own end, so a span costs a stack frame per link
below it. `SpineTexts::prime` (`src/symbol_map/extraction/subject_text.rs`)
asks for the outermost link's span while extracting the symbol map, and a
debug `analyze` aborts with a stack overflow on the chain above. This is the
member-chain counterpart of the `Binary::span` cost (#575).

**Fix:** find the chain's start by looping down its receivers instead of
calling `span()` on the outermost link, the way #575 passes an operator
chain's start down, and propose an iterative `span()` upstream.

## Type comparison

No outstanding items.

## Conditional return types

No outstanding items.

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

## Narrowing

No outstanding items.

## Array types

No outstanding items.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B1029. The key type an iterable class declares through its ancestry is lost

**Impact: Medium · Complexity: Medium**

```php
/**
 * @template T
 * @implements \IteratorAggregate<int, T>
 */
class Coll implements \IteratorAggregate { /* getIterator(): ArrayIterator<int, T> */ }

/**
 * @template K
 * @template V
 * @param iterable<K, V> $it
 * @return array<K, V>
 */
function collect(iterable $it): array {}

/** @param Coll<string> $c */
function f(Coll $c, \SplFixedArray $f) {
    collect($c);             // array<mixed, string>; should be array<int, string>
    iterator_to_array($c);   // array<string>; should be array<int, string>
}
```

An `iterable<K, V>` parameter binds `V` from an object argument's
`Iterator`/`IteratorAggregate` ancestry but leaves `K` unbound, and
`iterator_to_array()` (`array_func_rules.rs`) keeps only the value type. The
same goes for `SplFixedArray<string>`, whose `Iterator<int, TValue>` key is
fixed by the stub. For a class that is not generic itself
(`@implements \IteratorAggregate<int, string>`, `getIterator()` returning
`Traversable<int, string>`), `iterator_to_array()` loses the value as well and
gives plain `array`. Read both types from the ancestry once and use them for
binding and for the iteration helpers. Psalm's `inferIterableFromTraversable`
and `iteratorToArrayWithGetIterator*` (`tests/psalm_assertions/function_call.php`)
are skipped for this.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

### B1030. `__CLASS__` in a class constant initializer reads `''`

**Impact: Low · Complexity: Low**

```php
namespace App;
class C { const CLS = __CLASS__; }
C::CLS;   // ''; should be 'App\C'
```

Inside a class constant, `__CLASS__` is the class's name (`__METHOD__`,
`__FUNCTION__` and `__TRAIT__` are `''` there, and PHPantom has those right).
The constant initializer is folded without the enclosing class, so it gets
the outside-a-class value. Psalm's
`classMethodTraitAndFunctionInConstInitializersAreStrings`
(`tests/psalm_assertions/constant_test.php`) is skipped for this.

### B1031. A constant initializer using `PHP_EOL` or `~` on a string has no type

**Impact: Low · Complexity: Low**

```php
class Foo {
    const BAR = "bar" . PHP_EOL;   // nothing; should be a non-empty string
    const B = ~"aa";               // nothing; should be string
}
```

The constant folder gives up on a concatenation with a predefined constant
and on bitwise-not of a string, so the class constant has no type at all
rather than a wider one. Psalm's `classConstConcatEol` and
`bitwiseNotClassConstant` (`tests/psalm_assertions/constant_test.php`) are
skipped for this.

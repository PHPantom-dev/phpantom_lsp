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
project's `config/app.php` overflows first). PHPantom's own walkers already
loop over an operator chain's left spine, so for operator chains this is the
recursion that is left.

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
hooks in. Check whether a newer mago already does before filing it upstream,
then bump. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

### B972. Long fluent chains recurse once per link and are re-parsed at every call

**Impact: Low-Medium · Complexity: Medium**

```php
$out = $start->self()->self()->self() /* … 10,000 links … */;
```

Two of PHPantom's own walks still take a stack frame per link of a fluent
chain:

- `SubjectExpr::parse` (`src/type_engine/subject_expr.rs`) peels one `->`
  link per call to `parse_callee`, scanning the text left of it each time.
  The argument-count, argument-type and void-result checks resolve every call
  through `resolve_callable_target_inner`, which parses that call's text
  again, so each call re-parses the whole chain before it. Release `analyze`
  of a single file takes 1.3 s at 1,000 links, 7 s at 2,000, 22 s at 3,000
  and 49 s at 4,000, nearly all of it in this parser. A debug build spends
  about 2.5 KiB of stack per link here, so the 3,000-link
  `generated_length_method_chain_does_not_overflow` hover test needs more
  than 7.5 MiB of its 8 MiB.
- `walk_closures_in_expr`
  (`src/type_engine/variable/forward_walk/closure_walk.rs`) loops over an
  operator chain's spine but recurses into a method call's receiver (through
  `walk_closures_in_call`) and a property access's object. The release build
  overflows the diagnostic worker's stack at about 10,000 links.

**Fix:** split a chain into its links in one pass and build the nested
`SubjectExpr` innermost first, and walk the receiver spine in
`walk_closures_in_expr` in a loop the way its `Binary` arm does. The test only
hovers, so give it a diagnostic pass too. A run shows only the first
overflow, so other walks may surface once these two are fixed.

## Type comparison

No outstanding items.

## Conditional return types

### B1015. A conditional return on a callback's template is evaluated before the callback binds it

**Impact: Low-Medium · Complexity: Medium**

```php
/** @template TModel of Model */
class Query {
    /**
     * @template TReturn
     * @param callable($this): TReturn $callback
     * @return (TReturn is void|null ? $this : TReturn)
     */
    public function when(callable $callback): mixed {}
}

/** @param Query<User> $users */
function f(Query $users): void {
    $users->when(static function (Query $rows): void {}); // Query<User>|null
}
```

The `void` callback binds `TReturn` to `void`, so the condition holds and
the call returns `$this`, `Query<User>`. PHPantom answers with both
branches joined, as if `TReturn` were still unbound when the condition was
read. Evaluate the conditional return after the method-level templates are
bound from the arguments, including from a closure's return type.

## Standard-library return types

### B1016. `RecursiveIteratorIterator` yields the top level's entries instead of the leaves

**Impact: Low-Medium · Complexity: Medium**

```php
foreach (new RecursiveIteratorIterator(new RecursiveArrayIterator(['a' => [1, 2]])) as $key => $value) {
    // $key: string, $value: list{1, 2}; PHP yields 0 => 1 and 1 => 2
}
```

`RecursiveIteratorIterator` walks down to the leaves (in its default
`LEAVES_ONLY` mode), but PHPantom types its keys and values as the inner
iterator's own entries, which for an array iterator are the nested arrays
themselves. For a `RecursiveDirectoryIterator` the two happen to agree.
Type the leaves: an array iterator's non-array values, with their keys, or
`mixed` where that cannot be worked out.

## Narrowing

### B1006. A check that contradicts a docblock-only type narrows to `never`

**Impact: Medium · Complexity: Medium**

```php
/** @param string $identifier */
function quote($identifier): string {
    if ($identifier instanceof \Zend_Db_Expr) {
        return $identifier->__toString(); // "Cannot call method __toString() on never"
    }
    return $identifier;
}

/** @param HeaderParameterInterface[] $parameters */
function check(array $parameters): void {
    foreach ($parameters as $parameter) {
        if (!$parameter instanceof HeaderParameterInterface) {
            throw new \InvalidArgumentException($parameter->getName()); // on never
        }
    }
}
```

A type only a docblock declares is not enforced: the value can be
anything, and the check is how the code guards against that. Narrowing it
as if PHP had checked it turns the guarded branch into `never`, and every
member access there is reported. A native type is certain, so the same
check against `string $identifier` is dead code and `never` is right
there. Narrow a docblock-only type that the check contradicts to the
checked class (positive `instanceof`) or leave it unnarrowed (negative),
as PhpStorm does, rather than to `never`. 48 reports in Magento core's
baseline, most of them this shape.

### B1017. `??` with an offset or a property on its left narrows neither side

**Impact: Medium · Complexity: Medium-High**

```php
/** @param array{first: int|null} $values */
function f(array $values, Inner $set, ?string $fallback): void {
    $values['first'] ?? ($values['first'] = 7);
    $values['first'];        // int|null, should be int
    $set->ro ?? $fallback;   // ?string: `ro` is a promoted readonly string, always set, so `string`
}

/** @param array{first?: int} $values */
function g(array $values): void {
    $values['first'] ?? dump($values);   // array{first?: int}, should be array{}
}
```

The forward walker's `coalesce` (`src/type_engine/variable/forward_walk/expr.rs`)
narrows a plain variable for the fallback, but an offset or a property
reaches it unnarrowed (`null` or missing), and the scope after the `??`
joins the fallback's scope with the one before the expression instead of
with the left side's non-null world. So a fallback that writes the offset
leaves it nullable, a shape keeps the key the fallback proved missing, and
a left side that is never `null` (a set, non-nullable property or a
required non-nullable key) still lets the fallback run. Narrow the left
side to unset-or-null for the fallback, to set-and-not-null for the world
where the fallback did not run, and join those two.

### B1018. A check on `$x ?? <default>` does not narrow `$x` through a custom assertion or a string check

**Impact: Low-Medium · Complexity: Medium**

```php
/** @phpstan-assert-if-true !=null $value */
function filled(mixed $value): bool {}

/** @param array{title?: string} $content */
function f(array $content, ?string $secret): void {
    if (filled($content['title'] ?? null)) {
        $content['title'];   // ?string, should be string
    }
    if (str_starts_with($secret ?? '', 'sk_')) {
        $secret;             // ?string, should be non-null
    }
}
```

A built-in type check sees through the `??` (`is_string($a['k'] ?? null)`
narrows `$a['k']`), but an `@phpstan-assert-if-true` function and the
`str_contains()` / `str_starts_with()` / `str_ends_with()` narrowing do not
map their argument back to the coalesced subject. A `null` or `''` default
the check rules out proves the subject set and not `null`.

### B1019. A variable a `while` condition assigns keeps the facts of the iteration before

**Impact: Medium · Complexity: Medium**

```php
/** @param list<string> $items */
function depth(array $items): void {
    $depth = 0;
    while (($item = array_shift($items)) !== null) {
        if ($item === '(') {
            $depth++;
        }
        if ($item === ')') {
            $depth;   // 0, should be int<0, max>
        }
    }
}
```

The facts tying `$depth` to `$item` (`$item` is not `(`, so `$depth` was not
counted up) are carried into the next iteration as though `$item` kept its
value. It does not: the condition assigns it afresh each time. A `foreach`
value variable already drops those facts each iteration (the same body
under `foreach ($items as $item)` gives `int<0, max>`); a variable the loop
condition assigns needs the same treatment. A guard on a variable the loop
never changes (`$mode` instead of `$item` above) should keep its facts,
which PHPantom gets right today.

### B1020. `isset($shape[$key])` with a union of literal keys widens the read to every entry's value

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param array{path?: string, query?: string, port?: int} $parts */
function f(array $parts): void {
    foreach (['path', 'query'] as $part) {
        $parts[$part] ?? null;       // string|null, right
        if (isset($parts[$part])) {
            $parts[$part];           // string|int, should be string
        }
    }
}
```

Without the `isset()` the read takes only the named entries, so the
narrowing is what loses the key: it seeds the read from the shape's value
types as a whole. `parse_url()`'s components read in a loop like this feed
`string|int` into string functions under `strict_types`.

## Array types

### B1021. The `Type|Item[]` docblock idiom loses its item type

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/**
 * @param array|Order[] $array
 * @param \Generator|Order[] $generator
 */
function f($array, $generator): void {
    $array;                          // array|array<Order>, should be array<Order>
    iterator_to_array($generator);   // array, should be array<Order>
}
```

PHPStan reads `Type|Item[]` as one iterable of `Item`, and PHPantom does so
for `\Generator|Order[]` (`Generator&iterable<Order>`), but a bare `array`
is left beside `array<Order>` rather than merged into it, and
`iterator_to_array()` does not read the item type from the intersection.

## Laravel

No outstanding items.

## Blade

### B1009. A layout's own imports do not reach the types it hands its children

**Impact: Low-Medium · Complexity: Low-Medium**

```blade
{{-- resources/views/layouts/app.blade.php --}}
@use('App\Models\User')
@php
/**
 * @bladestan-signature
 * @var User $user
 */
@endphp

{{-- resources/views/profile.blade.php --}}
@extends('layouts.app')
@section('body')
{{ $user->email }}
@endsection
```

In the layout, `$user` is an `App\Models\User`. In the child it is a global
`User` instead. `blade_layout_vars` (`src/blade/layout.rs`) carries the
layout's `@var` types into the child as the layout wrote them, and
`docblock_type` (`src/blade/backing_class.rs`) looks each name up as though
it were already fully qualified, so the layout's `@use` imports never take
part. The names should be resolved against the layout's own imports
(`use_directives` in `src/blade/use_directive.rs` reads them) before they
are written into the child. A name the layout writes fully qualified
(`\App\Models\User`, as `tests/integration/blade_layout.rs` does) is
unaffected.

## Templates

### B1022. A callable parameter returning `array<K, V>` binds neither template from the closure

**Impact: Medium · Complexity: Medium**

```php
/**
 * @template TKey of array-key
 * @template TValue
 */
final class Coll {
    /**
     * @template K of array-key
     * @template V
     * @param callable(TValue, TKey): array<K, V> $callback
     * @return self<K, V>
     */
    public function mapWithKeys(callable $callback): self {}
}

/** @param Coll<int, string> $names */
function f(Coll $names): void {
    $names->mapWithKeys(fn (string $name) => [strtolower($name) => $name]); // Coll<array-key, mixed>, should be Coll<string, string>
}
```

Laravel's `Collection::mapWithKeys()` is declared this way. A callable
returning a bare template (`callable(TValue): R`) or a `list<V>` binds it,
but `array<K, V>` binds neither `K` nor `V`, from the closure's body or
from its declared return type alike.

### B1023. `foreach` over a class that overrides `getIterator()` reads the parent's iterator type

**Impact: Medium · Complexity: Medium**

```php
final class Period extends DatePeriod {
    public function getIterator(): Generator { yield 0 => new DateTimeImmutable(); }
}

final class Dates extends DatePeriod {
    /** @return Generator<int, DateTimeImmutable> */
    public function getIterator(): Generator { yield 1 => new DateTimeImmutable(); }
}

function f(Period $period, Dates $dates): void {
    foreach ($period as $date) {}   // DateTimeInterface, should be mixed
    foreach ($dates as $date) {}    // DateTimeInterface, should be DateTimeImmutable
}
```

The iteration types come from the generic arguments `DatePeriod`
implements `IteratorAggregate` with, not from what the subclass's own
`getIterator()` declares. Carbon's `CarbonPeriod` has this shape, so
iterating one types each date as `DateTimeInterface`, which has none of
Carbon's methods. Read the iteration types from the `getIterator()` the
class resolves to.

### B1024. A property's `@var` is not reconciled with its native type

**Impact: Medium · Complexity: Medium**

```php
class Cart {
    /** @var mixed */
    public Circle $mixedDoc;        // mixed, should be Circle

    /** @var iterable<int> */
    public array $iterableDoc = []; // iterable<int>, should be array<int>
}

class Holder extends Circle {
    /** @var Other */
    public parent $unrelated;       // Other, should be Circle

    /** @var array&callable */
    public \Closure $callableArray; // array&callable, should be Closure
}

/**
 * @template TNullable of string|null
 */
class Bounds {
    /** @var TNullable */
    public string $alone = '';
}
/** @param Bounds<'literal'> $bounds */
function f(Bounds $bounds): void {
    $bounds->alone;                 // string, should be 'literal'
}
```

The docblock type replaces the native one wholesale, even where it is
wider than it (`mixed`), only overlaps it (`iterable<int>` for `array`) or
contradicts it (`Other` for `parent`). PHP enforces the native type, so the
property holds what both allow: the docblock type where it fits inside the
native one, their intersection where they overlap, and the native type
where they contradict. A template `@var` goes the other way: the native
type wins even where the template's binding fits inside it.

## Framework names in strings

No outstanding items.

## Name resolution

### B1007. A by-reference argument of a method on a variable is reported as undefined

**Impact: Medium · Complexity: Medium**

```php
$loader = new Loader();                     // load(string $t, ?int &$signature)
$loader->load($token, $signature);          // "Undefined variable $signature"
$this->loader->load($token, $signature);    // same
```

The undefined-variable check knows a method's by-reference parameters
only when the call is on `$this` or on `new Foo()`: the scope collector
(`src/scope_collector/collector.rs`) reads the receiver's class from the
syntax, and any other receiver's arguments are walked as reads. Resolve
the receiver through the forward walker, as every other consumer does,
so a by-reference parameter of the resolved method is a write.

### B1010. Semantic export names a global constant used in a namespace by the namespaced name

**Impact: Low-Medium · Complexity: Low**

```php
namespace App;

echo PHP_EOL; // resolved_symbol "App\PHP_EOL"
```

A constant occurrence's `resolved_symbol` (`src/semantic_export/occurrences.rs`)
is the name `FileContext::resolve_name_at` makes of the reference, and that
is the class rule: a name nobody imported goes into the current namespace.
PHP falls back to the global constant when the namespace has none, and so
does the constant loader that decides the occurrence is resolved, so every
global constant read unqualified in namespaced code is exported under a name
no constant has. A function occurrence already exports the name of the
function the loader found. Export the name of the constant that resolved,
which `Backend::resolve_constant_fqn_at` (`src/resolution/loaders.rs`) gives.

### B1011. A constant named in a `defined()` or `constant()` string is read relative to the namespace

**Impact: Low · Complexity: Low**

```php
namespace App;

const DEBUG = true;

if (defined('DEBUG')) {} // hover and go-to-definition find App\DEBUG
```

A name in a string is always fully qualified, so `'DEBUG'` is the global
constant, which does not exist here. The symbol map records the string as a
`ConstantReference` just like a bare `DEBUG` in code, and hover,
go-to-definition and Copy Reference resolve both the same way, relative to
the file's namespace and imports. The reference index already keys the string
under the name as written. Mark the spans `try_emit_constant_name_span`
(`src/symbol_map/extraction/expressions/calls.rs`) emits so they are looked
up as written.

### B1012. A global function already loaded wins over the namespace's own function

**Impact: Low · Complexity: Low**

```php
// app/helpers.php, an autoload file not parsed yet
namespace App;
function now(): string { return ''; }

// app/Report.php
namespace App;
now(); // Laravel's global now() once its helpers are loaded, not App\now()
```

`find_or_load_declared_function` (`src/resolution/functions.rs`) tries each
source for every candidate before the next: the stub paths, then
`global_functions`, then the autoload function index, then the autoload
files, then the embedded stubs. A call to `now()` in `namespace App` has the
candidates `App\now` and `now`, so a global `now` that is already loaded, or
declared in a stub path, or a built-in whose stub was loaded earlier, wins
before the index is asked about `App\now`, though PHP calls `App\now`
whenever it exists. Constants were looked up the same way and now try each
candidate in every cheap source before the next (`find_constant` in
`src/resolution/constants.rs`). Do the same for functions, keeping the parse
of every autoload file and the negative cache for when no candidate turned
up.

## Code actions

### B1014. Extract Function drops a variable the enclosing loop reads on its next pass

**Impact: Low-Medium · Complexity: Medium**

```php
foreach ($items as $item) {
    echo $prev ?? '';
    $prev = $item;     // extracted, `$prev` becomes a local of the new function
}
for ($done = 0; $done < $len; $done += $written) {
    $written = fwrite($fh, substr($data, $done));   // same for `$written`
}
```

`ScopeMap::classify_range` (`src/scope_collector/scope_map.rs`) returns a
variable written in the range only when it is read after the range in
source order. Inside a loop, a read before the range runs again after it,
and so does a read in a `for` loop's step clause, so the extracted
function swallows a value the loop still needs. Treat a read anywhere in a
loop enclosing the range as a read after it. The scope collector records
only the `for` step clauses (`ScopeMap::for_steps`); this needs the span
of every loop.

## Miscellaneous

### B1013. A guarded read inside a closure is reported as an undefined variable

**Impact: Low-Medium · Complexity: Medium**

```php
function render(): void {
    $guarded = function (): void {
        if (isset($cache)) {}    // "Undefined variable $cache"
        echo @$label;            // same for `empty()` and `isset($x) && $x`
    };
    $extracted = function (array $row): void {
        extract($row);
        echo $title;             // "Undefined variable $title"
    };
}
```

The undefined-variable check (`src/diagnostics/undefined_variables/`)
checks the reads of every closure and arrow function in a function or
method, but it collects its guards (`isset()`, `empty()`, `@`, an
`isset()` earlier in an `&&`/`||` chain or in a branch condition) and its
bail-outs (`extract()`, variable variables, `compact()`) from the outer
body only, because each of those walkers stops at nested scopes. Collect
the guarded reads across nested closures and arrow functions, and decide
the bail-outs and the `compact()` names per frame.
### B1025. Docblock unions are not flattened: parenthesized groups, `never`, nested `?T`

**Impact: Low · Complexity: Low-Medium**

```php
/**
 * @param null|(100|101) $grouped
 * @param null|never $bottom
 * @param (?int)|float|null $nullable
 */
function f($grouped, $bottom, $nullable): void {
    strlen($grouped);   // int<0, max>, should be 0|3
    $bottom;            // null|never, should be null
    $nullable;          // ?int|float|null, should be float|int|null
}
```

The displayed type of `$grouped` is flat (`100|101|null`), but the
parenthesized group stays a union nested in the union underneath, which
`strlen()`'s literal evaluation (and anything else that reads the members)
does not see into. `never` is not dropped from a union, and a `?T` member
is not spread into it. Flatten docblock unions when they are parsed.

### B1026. A constant initialized with a ternary or `??` has no type

**Impact: Low-Medium · Complexity: Medium**

```php
const SPLIT = true ? 1 : 4;              // no type, should be 1
const COALESCE = 0 ?? 1;                 // no type, should be 0
const SHAPE = [SPLIT, 'c' => COALESCE];  // array, should be array{1, c: 0}
define('MIDDLE', true ? 0 : 1);          // no type, should be 0
```

A constant whose initializer is a ternary or a `??`, declared with `const`
or `define()`, resolves to nothing, and an array holding one loses its
shape, so every read of the constant is untyped. Fold both forms the way
the other constant expressions are folded, joining the two values where
the condition is not known.


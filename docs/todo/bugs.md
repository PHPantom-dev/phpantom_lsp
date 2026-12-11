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

No outstanding items.

## Standard-library return types

No outstanding items.

## Narrowing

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

## Array types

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

### B1074. A spread of an array whose size varies gives a list in an array literal

**Impact: Low · Complexity: Medium**

```php
/** @param array{0: int, 1?: int} $list */
[...$list, $x];         // list<int>; should be list{0: int, 1: int, 2?: int}

$l = $b ? [1, 2] : [1, 2, 3];
[...$l, $x];            // list<1|2|3|int>; should be list{0: 1, 1: 2, 2: int, 3?: int}
```

A spread of a shape with an optional entry, or of a union of shapes of
different sizes, leaves the next integer key one of several, and the literal
falls back to a list. It should keep the entries every alternative has and
mark the rest optional. PHPStan's `bug-15247.php` (`tests/phpstan_nsrt/`) is
skipped for this.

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

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

No outstanding items.

## Framework names in strings

### B1075. A DBAL query builder's table names are still class references outside `unknown_class`

**Impact: Low · Complexity: Medium**

```php
$conn->createQueryBuilder()
    ->from('users', 'u')                          // `users` is a class reference
    ->innerJoin('u', 'orders', 'o', 'o.user_id = u.id');
```

DQL is picked out of a call by its method name when the symbol map is built,
before any types are known, and DBAL's query builder shares the names
`from()`, `innerJoin()` and `leftJoin()`. So the table names DBAL takes there
become class reference spans too. `unknown_class` now checks that the call's
receiver is Doctrine ORM's before reporting one, but every other feature reading
the spans does not: semantic tokens colour the table names as classes, hover and
go-to-definition look them up, and since class names are case-insensitive,
find references and rename of a global class such as `User` reach a DBAL
`from('user')`. The receiver check has to happen once, where every consumer
sees its result, instead of in each consumer.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.

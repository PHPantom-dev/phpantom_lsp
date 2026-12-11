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

### B1077. `in_array()` does not intersect an object needle with the haystack's element type

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param list<Writable> $streams */
function f(Readable&Seekable $stream, array $streams): void {
    if (in_array($stream, $streams, true)) {
        $stream;   // Writable; should be Readable&Seekable&Writable
    }
}

/** @param list<Readable&Writable> $streams */
function g(Readable $stream, array $streams): void {
    if (in_array($stream, $streams, true)) {
        $stream;   // Readable; should be Readable&Writable
    }
}
```

A strict `in_array()` that holds proves the needle is one of the haystack's
elements, so it is both what it was and what they are. With an
intersection-typed needle and unrelated element interfaces the needle's own
type is replaced by the element type, and its members stop resolving. With a
needle the elements refine, nothing is narrowed. Only a needle already
narrower than the elements comes out right. Mago's
`in_array_intersection_without_repeats.php` (`tests/mago/`) is skipped for
this.

### B1078. An assignment in the right operand of `||` or `&&` forgets what the left operand proved

**Impact: Medium · Complexity: Medium**

```php
$foo = maybe_string();          // ?string
$foo !== null || ($foo = '');
$foo;                           // ?string; should be string

$bar === null && ($bar = 'default');
$bar;                           // ?string; should be string

if ($value !== null || $flag && ($value = 'default')) {
    $value;                     // ?string; should be string
}
```

After a short-circuit expression the variable is the join of two paths: the
right operand ran (its assignment holds), or it was skipped (the left
operand decided, so its narrowing holds). The skipped path is joined in with
the type from before the expression instead of the type the left operand
narrowed it to, so the `null` comes back. The same join is missing for the
true branch of an `if` whose condition nests the assignment under a second
operator. This is the common `$x !== null || ($x = default)` and
`$x or $x = default` idiom, and every later use reports a nullable value.
Mago's `short_circuit_assignment_type_propagation.php` (`tests/mago/`) has
seven lines skipped for this.

## Array types

No outstanding items.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

No outstanding items.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.

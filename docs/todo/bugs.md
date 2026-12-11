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

## Array types

No outstanding items.

## Laravel

No outstanding items.

## Blade

### B1079. `@break(2)` and `@continue(2)` are read as a condition, not a level

**Impact: Low · Complexity: Low**

```blade
@foreach ($groups as $group)
    @foreach ($group->items as $item)
        @break(2)
    @endforeach
    {{ $group->name }}   {{-- never runs; read as reachable --}}
@endforeach
```

Blade compiles `@break(<integer>)` to `break N;` and `@continue(<integer>)`
to `continue N;`, with a level below one raised to one (`compileBreak()` and
`compileContinue()` in `CompilesLoops`). Only an argument that is not an
integer literal is a condition. The preprocessor
(`src/blade/preprocessor/directive.rs`) turns every argument into
`if (…) break;`, so `@break(2)` leaves one loop where Blade leaves two, and
`@break(0)` never leaves where Blade always does. Code the jump skips is read
as reachable, and a variable keeps what a path that cannot run assigned to
it. Emit `break N;` or `continue N;` when the argument matches Blade's own
test (`/\(\s*(-?\d+)\s*\)$/`). Tusk PHP's
`internal/framework/laravel/blade/testdata/controlflow/` pairs 24 views with
Laravel's compiled output for them, and is the set to port with the fix.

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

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

No outstanding items.

## Narrowing

### B978. A `mixed` variable reads as `object` after an `is_object()` `if`/`else`

**Impact: Medium · Complexity: Medium**

```php
function f(mixed $u) {
    if (is_object($u)) {
        $x = 1;
    } else {
        $x = 2;
    }
    // $u is object, should be mixed
}
```

The two branches leave `object` and `mixed~object`. The join gives the
`mixed~object` entry back what `object` held, so it becomes `mixed`, but
keeps the `object` entry beside it, and `PhpType::union([object, mixed])`
stays `object|mixed` rather than absorbing into `mixed`. Readers then take
`object`. With the branches the other way round (`!is_object($u)`) the
answer is `mixed`. Drupal's `RequestHandler::createArgumentResolver()`
reports a `@param mixed` argument as `object` because of this.

**Fix:** when the joined `mixed` covers a sibling entry, drop the sibling
(or make a union holding plain `mixed` collapse to it), checking that
completion on a class-typed sibling (`$x instanceof Foo` / else) keeps the
behaviour PHPStan has, which is `mixed`.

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

### B980. A cancelled search leaves its progress open

**Impact: Medium · Complexity: Low**

Reported as #603 by the developer who added PHPantom to OpenIDEA, which
ships a workaround for it (`ignored-progress-token-prefixes = ["find_references",
"goto_implementation"]` in its `languages/php.toml`). When the client
cancels a Find References or Go to Implementation request after its
progress has begun, the client gets `Canceled` but never a
`$/progress` `end` for the token the server created, so the progress bar
stays up. `run_with_progress` in `src/server.rs` sends `progress_end` after
awaiting the blocking work; cancelling the request drops that future at
the await, and the cleanup after it never runs while the detached worker
carries on.

**Fix:** end the progress from a guard that runs when the future is
dropped (spawning the `end` notification), or from the worker itself, so
every token that got `begin` gets exactly one `end`. Test it by cancelling
a references request mid-scan.

### B979. `catch` and `finally` do not see what the `try` body assigned

**Impact: Medium · Complexity: Medium**

```php
function a(): void {
    try { $x = 1; } catch (\Exception $e) {
        $x; // nothing; PHPStan: 1 (possibly undefined)
    }
}
function b(): void {
    $x = 0;
    try { $x = 'a'; } catch (\Exception $e) {
        $x; // 0; PHPStan: 0|'a'
    }
}
function c(): void {
    try { $x = 1; $x = 'a'; } finally {
        $x; // 'a'; PHPStan: 1|'a'
    }
}
```

An exception can be thrown after any statement of the `try` body, so a
`catch` block starts from the state before the `try` joined with the state
after each assignment in it, and `finally` additionally joins the end of
the `try` and of every `catch`. The forward walker enters `catch` with the
pre-`try` scope only, and `finally` with the scope at the end of the `try`.
Found by Phoxite's flow tests (`branches_merge`).

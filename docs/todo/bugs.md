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

No outstanding items.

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

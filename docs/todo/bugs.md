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

### B872. Generic callable types (`Closure<T>(T): T`) are not supported

**Impact: Low · Complexity: Medium (blocked on mago)**

```php
/** @param Closure<TRet of mixed>(TRet $val): TRet $c */
function f(Closure $c, int $i) {
    $c;       // Closure, should be Closure<TRet>(TRet): TRet
    $c($i);   // mixed, should be int
}
```

Callable/Closure types with their own template list are not parsed, so the signature is lost and calls cannot bind the per-call template (also when returned from a generic function or nested).

**Blocked on:** `mago-phpdoc-syntax` has nowhere to put a callable's template
list (its `CallableType` holds only the keyword, parameters and return type),
so the type cannot be read at all. Add the template list to mago's callable
type upstream and bump the dependency first.

**Fix:** once mago parses it, give `CallableType` in `src/php_type/` a
template list, carry it through `parse.rs`, and bind those templates
per call when the callable is invoked.

**Cases** (PHPStan `nsrt/`, 12 assertions): `generic-callables.php` (12).

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.

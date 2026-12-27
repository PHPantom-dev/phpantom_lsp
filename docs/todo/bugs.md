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

## Enums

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

## Workspace indexing

No outstanding items.

## Miscellaneous

### B1203. A built-in method newer than the target PHP version is "not found" when its stub has no `@since` tag

**Impact: Low · Complexity: Low**

```php
// PHP 8.0 project
function f(mysqli_result $r, ReflectionClass $c): void {
    $r->fetch_column(); // Method mysqli_result::fetch_column() not found
    $c->isEnum();       // Method ReflectionClass::isEnum() not found
}
```

Both should report `requires_newer_php` ("requires PHP 8.1, the project
targets PHP 8.0"), as methods with a `@since` tag do. These stubs state the
version only as `#[PhpStormStubsElementAvailable('8.1')]`, and
`introduced_after_target` (`src/parser/classes/methods.rs`) keeps a method
only when the tag agrees, because the range alone also marks a changed
signature. A method whose every declaration in the class starts after the
target was introduced by the earliest of them, tag or not. Its `since` then
has to come from the range, and the build-time version index
(`src/stub_tags.rs`), which decides which member names
`requires_newer_php` looks at, has to read the attribute too. Functions
(`mysqli_fetch_column()`) have the same gap in `src/parser/functions.rs`.

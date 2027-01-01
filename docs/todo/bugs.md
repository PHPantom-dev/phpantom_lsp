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

### B1264. A `mixed` value checked with `property_exists()` is rejected as an object argument

**Impact: Medium · Complexity: Medium**

```php
/** @param mixed $node */
function visit($node): void
{
    if (property_exists($node, 'tagName')) {
        report($node); // expects object|null, got object|string
    }
}
```

The check narrows `mixed` to `object|string`
(`narrow_to_member_check_domain` in
`forward_walk/cond_narrowing/member_exists.rs`), and the argument check
then rejects the `string` half. Without the guard the call is accepted, so
checking the value is what makes it an error. 1.1.0 reports nothing here.
Moodle has four such reports: three in `grade_category.php`, one in
`brickfield_accessibility_header_test.php`. PHPStan leaves `mixed` alone for
`property_exists()`. For `method_exists()` it narrows to
`class-string|object&hasMethod(name)`, and reports the call from level 7.

## Generics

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

### B1266. The hook a Drupal `#[ReorderHook]` or `#[RemoveHook]` names is a plain string

**Impact: Low · Complexity: Low**

`#[ReorderHook('entity_presave', class: …, method: …, order: …)]` and
`#[RemoveHook('entity_presave', class: …, method: …)]` name a hook as
`#[Hook]` does, but only `#[Hook]` is read
(`emit_drupal_hook_attribute_spans()`). Find references on the hook misses
them, as with the one in core's `workspaces` module
(`src/Hook/EntityOperations.php`). They do not implement the hook, so they
must not be listed as implementations.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Workspace indexing

No outstanding items.

## Miscellaneous

No outstanding items.

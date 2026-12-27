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

#### B1204. A project's subclass of `SimpleXMLElement` counts as always truthy

**Impact: Low · Complexity: Medium**

```php
class Feed extends SimpleXMLElement {}

function f(Feed $feed): void {
    $empty = (bool) $feed; // typed `true`, but an empty element is `false`
    if (!$feed) {
        $feed;             // the class drops out, though it can get here
    }
}
```

`PhpType::truthiness()` decides from the class name alone, so it knows
the built-in classes that convert to `false` (`GMP`, `BcMath\Number`,
`SimpleXMLElement`, `SimpleXMLIterator`) but not a class extending one.
The two numeric classes are final, so only the XML ones are affected. The
callers that narrow or cast need the hierarchy to answer this.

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

No outstanding items.

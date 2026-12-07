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

### B998. `@property` and `@method` keep `Collection|Item[]` as a union

**Impact: Medium · Complexity: Low**

```php
/**
 * @property-read Coll|Item[] $children
 * @method static Coll|Item[] all()
 */
class Holder { /* __get, __callStatic */ }

/** @param Coll|Item[] $items */
function test(Coll $items, Holder $h): void {
    $items;           // Coll&iterable<Item>, as PHPStan
    $h->children;     // Coll|array<Item>, should be Coll&iterable<Item>
    Holder::all();    // Coll|array<Item>, should be Coll&iterable<Item>
}
```

The old `Collection|Item[]` spelling (a non-generic iterable class
together with an array of its items) means a collection of `Item`.
`@param` and `@return` already read it that way. `@property`,
`@property-read` and `@method` keep the raw union instead, so
`$h->children->first()` loses the item type. Laravel models documented
by laravel-ide-helper use this form for every relation
(`@property-read Collection|Comment[] $comments`). The same reading
has to apply to every tag that carries a type.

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

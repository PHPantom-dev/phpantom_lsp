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

### B994. A `foreach` whose element type is unknown keeps the variable's earlier type

**Impact: Medium · Complexity: Medium**

```php
class Coll implements \IteratorAggregate {
    public function getIterator(): \Iterator { return new \ArrayIterator([]); }
}
$item = null;
foreach (new Coll() as $item) {
    useProduct($item);   // "expects Product, got null"
}
```

When nothing settles a `foreach`'s element type (an `IteratorAggregate`
whose `getIterator()` returns a plain `\Iterator`, a collection with no
template), `reset_foreach_target` puts back what the value variable held
before the loop. That keeps an outer variable of the same name intact when
the loop shadows it, but inside the loop the variable holds an element,
never its earlier value, so a `$item = null;` written before the loop (as
Magento's `Magento_Catalog::product/list/items.phtml` does) types every
element as `null`. Bind the target to `mixed` when the element type is
unknown, and only keep the earlier type for a loop that may run zero times,
after it. Magento core's baseline reports 8 such arguments.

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

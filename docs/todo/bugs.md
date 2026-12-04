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

### B981. Extract function accepts selections whose behaviour it changes

**Impact: Medium · Complexity: Medium**

```php
function f($x) {
    if ($x) {          // select the if
        return 1;
    }
    return 2;
}
```

The early return becomes `if (!fGuard($x)) return 1;` with the guard
declared `fGuard(int|float|string|array|false|null $x)` and
`@param 0|0.0|''|'0'|array{}|false|null $x`: the parameter is typed with
what `$x` is *after* the selection (narrowed by the `if`), not what it
is on entry, so `f(true)` or `f(new Foo)` now throws a `TypeError`.

The action is also offered where extracting changes what runs:

- `yield $a;` moves into a function that is now a generator nobody
  iterates.
- `echo $$n;` reads a variable of the caller's scope by name, which the
  new function does not have.
- `$r = &$a;` and `global $g;` are offered but resolve to no edit at all.

Parameters of an extracted function must take the type at the start of
the selection, and selections holding `yield`, variable variables,
reference assignments, or `global`/`static` declarations should not
offer the action. Phoxite's
`extract_method_is_refused_where_control_or_variables_would_change`
lists these (ported in `tests/phoxite/refactor_refusals.rs`, skipped
until fixed).

### B995. Renaming a function or constant ignores the imports of the files that call it

**Impact: Low · Complexity: Medium**

```php
namespace App;
use function Other\money;
slugify();   // rename App\slugify to money: now calls Other\money()
```

Rename refuses a name the function's own namespace already declares,
but not one a calling file already imports under `use function` (or
`use const` for a constant), nor, for a namespaced function, a global
function of that name that unqualified calls in the namespace fall back
to today. The renamed call then reaches the other function. Refuse such
a rename, or qualify the call sites it would capture.

## Miscellaneous

No outstanding items.

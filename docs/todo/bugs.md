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

### B1181. A class that extends another through an alias is not known as its subclass

**Impact: Low · Complexity: Medium**

After `class_alias(App\Order::class, 'Sale')`, `class Rush extends \Sale` is
left out wherever subclasses are searched for from `App\Order`: Go to
Implementation does not list it, Find References on `Order::go()` leaves out
`(new Rush())->go()`, and Find References on the constructor leaves out
`new Rush()`.

`index_inheritance` in `src/symbol_index.rs` files a class under the parent
name it writes, so its edge sits under `Sale`, where a walk down from
`App\Order` never looks. Which class the alias names can be learned after the
subclass is indexed, and can change, so the edge has to follow the alias.

## Code actions

### B1176. An import with no `;` yet swallows the code below it

**Impact: Medium · Complexity: Low**

`scan_use_statements` (`src/diagnostics/use_statements.rs`) follows a
`use` until the next line with a `;`, whatever comes in between. While an
import is still missing its `;`, the scan takes the next import, or the
start of the class below, as part of it:

```php
use App\Models\Order

class OrderController
{
    private int $total = 0;
}
```

"Import class" for a name that sorts after `Order` then writes the new
`use` inside the class. Namespace rename and import aliasing read the same
scan.

**Fix:** end an unterminated import at the end of its own text: stop
following it at a line that cannot continue an import list (a blank line
followed by a declaration, another `use`, any other statement). Imports
that wrap over several lines, with or without a group, have to keep
working.

## Workspace indexing

No outstanding items.

## Miscellaneous

No outstanding items.

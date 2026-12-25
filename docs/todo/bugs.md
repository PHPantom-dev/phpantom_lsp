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

### B1182. A string-key table built while an edited file is parsed is kept with the old classes

**Impact: Low · Complexity: Medium**

`invalidate_for_uri` drops the tables before the edited file is parsed. A
table built after that drop, but before the parse is published, reads the
classes of the previous parse and is kept until the next edit that drops it.
This affects the tables read from parsed classes: gate abilities (policy
methods, and `Gate::define()` through the gate index that
`refresh_laravel_gates` updates last) and discovered event listeners. A
component class or rule file that changed on disk has the same gap between
`clear_file_maps` and its new parse. Found by reading the code, not
reproduced.

The routes are covered: `forget_routes_read_before` drops them again when
the batch is published. The others need the same, without a class the build
itself loads lazily counting as a change to it.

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

### B1181. A file changed on disk while the project is indexed can keep its old contents

**Impact: Low · Complexity: Medium**

The workspace index parses a batch of files and publishes the results
together at the end. When one of them changes on disk in between,
`reindex_files_batch` purges it and parses it again, and the batch can
then publish the older parse over the new one. The purge waits for
lookups that are parsing a changed file (`parse_inflight`), but
`parse_batch_parallel` takes no claim there. Found by reading the code,
not reproduced yet.

**Fix:** have `apply_ast_index_parse_results_batch` drop the result of a
file that was purged after the batch read it, as it already does for a
file that is open in the editor.

## Miscellaneous

No outstanding items.

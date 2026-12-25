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

### B1179. A string-key table built while one of its files changes is kept without the change

**Impact: Low · Complexity: Medium**

`cached_laravel_enumeration` stores whatever its build returned. When a
file the build already read changes before the build is stored, the edit
clears an empty slot, and the stale table is then kept until the next edit
that drops it. This affects config keys and trees, view names and roots,
translations, gate abilities, validation rules and the rest. The rate
limiters have it for the drops that do not go through
`LaravelStringKeyCache::forget_routes` or name a file the catalog read:
`forget_laravel_class_catalogs`, the provider list files, and a new file
that registers a limiter. Found by reading the code, not reproduced.

The route table is already covered: `cached_route_enumeration` compares a
drop count taken before the build and checks the files edited meanwhile.
The other tables need the same with a count of their own each, so that an
edit to one table's files does not throw away the builds of all.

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

### B1177. A class changed on disk can keep resolving to its old version

**Impact: Medium · Complexity: Medium**

After `workspace/didChangeWatchedFiles` reports a changed file, a lookup
of one of its classes sometimes still answers from the version before the
change, and a member the new version adds is not found.
`definition_codeception::rebuilt_actor_actions_are_read_again` shows it:
run repeatedly with 48 copies at a time, 9 of 1,500 runs found no
definition for the new method of the rebuilt trait.

The likely cause, not confirmed yet: `reindex_files_batch` drops the
file's parse and the caches built from it, but does not reach work
already running on another thread, such as the diagnostics of an open
file. A parse that read the old text, or a class merged from the old
trait, is then published after the drop, and nothing drops it again.

**Fix:** confirm which of the two is published late, then discard a
result that was started before the drop.

## Miscellaneous

No outstanding items.

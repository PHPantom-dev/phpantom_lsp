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

No outstanding items.

## Code actions

No outstanding items.

## Workspace indexing

No outstanding items.

## Miscellaneous

No outstanding items.

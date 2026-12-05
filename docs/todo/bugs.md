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

### B996. Generated method stubs write another file's return type as it was written there

**Impact: Medium · Complexity: Medium**

```php
namespace App\Contracts;
use App\Models\Item;
interface Finder { public function find(): Item; }

namespace App\Views;
class Page implements Finder {}   // Implement methods: `find(): Item`, which is App\Views\Item
```

The parser keeps a method's native return type as written in its file,
where its parameter hints are resolved. `format_return_type` in
`signature_render.rs` then shortens that text against the file the stub
goes into, so a class the declaring file imports or reaches through its
namespace is written unqualified and unimported. Implement methods and
override completion share it. Write the return type from the resolved
names, through the imports of the file the stub goes into.

## Miscellaneous

No outstanding items.

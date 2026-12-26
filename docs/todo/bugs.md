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

No outstanding items.

## Code actions

No outstanding items.

## Workspace indexing

No outstanding items.

## Miscellaneous

### B1185. A request can miss an edit just made in another open file

**Impact: Low · Complexity: Medium**

`did_change` parses on a background task, and a request brings only its own
document up to date first (`parse_pending_edit` in
`src/backend/requests.rs`). An edit still waiting to be parsed in another
open file is not waited for. Adding a method to an open base class and
completing `$this->` in an open subclass straight away leaves the new method
out, or offers the one from the edit before. The same request 0.2 s later is
right.

### B1188. Workspace diagnostics of closed files go stale after an edit

**Impact: Medium-High · Complexity: Medium-High**

With `[diagnostics] workspace = true`, the pass runs once per session. Saving
a file re-diagnoses the open files the change can reach
(`open_files_affected_by_save`), and a closed file is only diagnosed again
once it has been opened and closed. Renaming a method of an interface leaves
every closed caller without an error, and fixing the callers' errors from the
declaring side leaves the errors standing. Files changed on disk (a branch
switch) have the same gap: `apply_watched_file_changes` re-diagnoses open
files only.

`narrow_to_affected` already works for any list of files. A prototype ran it
over the closed project files on save and put the result through the native
pass (release build, 32 cores, 2026-12-26):

| Renamed method | Files checked | Time | Checking every file instead |
| --- | --- | --- | --- |
| `PHPStan\Type\Type::describe()` | 920 of 2,438 | 0.7 s | 0.8 s |
| Magento's `ResourceConnection::getConnection()` | 8,986 of 38,030 | 1.2 s | 5.6 s |

Both ways gave the same diagnostics. What the prototype leaves out:

- An edit to a body only. The bodies a pass read are kept for open files
  alone (`bodies_read_from`), so closed files need them recorded too.
- A save while the pass, or an earlier refresh, is still running.
- Files changed on disk, and the changed files themselves.

### B1190. A mock helper that returns a bare `MockObject` loses the mocked class

**Impact: Low · Complexity: Medium**

```php
/** @var Product|MockObject */
private $product;

protected function setUp(): void
{
    // declared to return MockObject
    $this->product = $this->createPartialMockWithReflection(Product::class, ['getId']);
    $this->product->method('getId')->willReturn(1);
}
```

After the assignment the property holds the helper's `MockObject`, so
`'getId'` has no class to belong to: go-to-definition finds nothing, and Find
References on `Product::getId()` leaves it out. In a method that does not
assign the property, its declared type answers and both work. Magento's tests
build many of their mocks this way (`MockCreationTrait`).

`Product|MockObject` on a property means a mock of `Product`, and
phpstan-phpunit reads that union as `Product&MockObject`. Read that way, a
bare `MockObject` written to the property says less than its declaration does,
and the declared type could stay (`record_property_write_at` in
`src/type_engine/variable/forward_walk/property_writes.rs`).

### B1191. A file's diagnostics can differ from one run to the next

**Impact: Medium · Complexity: Medium**

Workspace diagnostics of the same files with the same build gave 68,844
problems in two of three runs on Magento core and 68,854 in the other
(release build, 32 cores, 2026-12-26). The ten that come and go are all in one
file, a copy of Laravel's `Illuminate\Database\Eloquent\Collection` without
the rest of the framework beside it: `type_mismatch_return` on each
`return $this->each->makeHidden(...)` and its siblings (got
`HigherOrderCollectionProxy<array-key, Model>`), and `type_mismatch_argument`
on two of the calls.

The files are the same each time and only the order the workers take them in
differs, so the likely cause is a class or a refinement cached under one
order and not the other. Whether it happens in a complete Laravel project has
not been checked.

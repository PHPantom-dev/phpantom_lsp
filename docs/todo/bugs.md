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

### B1186. Constructor arguments are lost when `new` is used without a variable

**Impact: Medium · Complexity: Medium**

With a generic `Box` whose constructor binds `T`, hover and go to definition
find nothing on the last member of `(new Box(new Post()))->get()->title`, or
of `unbox(new Box(new Post()))->title` where `unbox()` takes a `Box<T>` and
returns `T`. Completion at the same place is right, and so is everything once
the box is assigned to a variable first.

The receiver is kept as text, and that text has no constructor arguments:
`expr_to_subject_expr` in `src/symbol_map/extraction/subject_text.rs` lowers
an instantiation to its class name alone, and an instantiation used as an
argument is written as `new Box()`. `T` then has nothing to bind to.

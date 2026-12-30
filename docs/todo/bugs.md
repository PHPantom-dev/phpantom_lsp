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

### B1247. Diagnostics lose a variable a closure captures in a loop head

**Impact: Low · Complexity: Medium**

A closure written in a `do … while` condition, a `for` head or a later
`echo` value captures what ran before it in the same statement, but the
whole-file walk that diagnostics, Find References and
`analyze --resolutions` read gives it the scope from before the statement:

```php
do {
    $node = new Node();
} while (check(fn() => $node->id()));   // $node has no type in the closure

for ($node = new Node(); ; check(fn() => $node->id())) {}   // nor here
echo $node = new Node(), check(fn() => $node->id());        // nor here
```

Hover, completion and go-to-definition are right: they enter the closure from
the scope the walk reached it with (`try_enter_closure_from_reached_scope` in
`src/type_engine/variable/forward_walk/closures.rs`). `walk_body_forward`
(`forward_walk/mod.rs`) and `walk_top_level_statements`
(`forward_walk/diagnostic_walk.rs`) call `walk_closures_in_statement` with the
pre-statement scope for every part of the statement. The closures in these
parts have to be walked where `process_for`, `process_do_while` and the `echo`
arm reach them.

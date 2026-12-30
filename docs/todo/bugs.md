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

### B1248. A closure loses a variable written earlier in the same expression

**Impact: Low · Complexity: Medium**

A closure captures the variables as they are when it is created, but one
written after an assignment in the same expression does not see it:

```php
check($node = new Node(), fn() => $node->id());         // $node has no type
if (($node = next()) && check(fn() => $node->id())) {}  // hover only
```

`walk_closures_in_expr` (`forward_walk/closure_walk.rs`) and
`try_enter_closure` (`forward_walk/closures.rs`) walk the finished expression
again from the scope it started on. The first applies branch narrowing on the
way, so diagnostics are right for the `&&` form, but neither applies the writes
in between. Hover is right only in the parts
`try_enter_closure_from_reached_scope` handles (`echo`, loop heads) and in some
assignments; diagnostics miss the first form everywhere. The closures have to
be entered from the scope the expression walk (`forward_walk/expr.rs`) has when
it reaches them.

### B1249. A closure does not see the `@var` block above its statement

**Impact: Low · Complexity: Low**

A standalone `@var` block types a variable for the statement below it, but not
inside a closure written in that statement:

```php
/** @var Node $node */
check(fn() => $node->id());   // $node has no type in the closure
check($node->id());           // right without the closure
```

The same goes for `return`, `if` and `foreach`, except that hover is right in
the `foreach` head. `process_statement` applies the block, but
`walk_body_forward`, `walk_body_for_diagnostics` and `walk_top_level_block` copy
the scope they hand to `walk_closures_in_statement` before calling it, and
`try_enter_closure` runs before it too. An assignment's target must keep its old
type for the closure, as `process_expression_statement` arranges for the rest
of the right-hand side.

### B1250. Hover in a loop head ignores what the loop body writes

**Impact: Low · Complexity: Medium**

With the cursor in the head of a `while` or `for`, a variable the body assigns
is read as it was before the loop, inside a closure or not:

```php
$node = null;
while (check($node)) { $node = new Node(); }   // hover: null, should be Node|null
for (; ; check($node)) { $node = new Node(); } // hover: null, should be Node
```

Diagnostics are right. The head comes before the body, and `walk_body_forward`
stops at the first statement past the cursor, so the walks of the body that
`LoopBodyCtxs` (`forward_walk/loops.rs`) sets up do nothing. They have to cover
the whole body when the cursor is in the head, as the discovery walks do when it
is inside the body.

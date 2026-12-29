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

### B1238. Member access on a refined string is not reported

**Impact: Low · Complexity: Low**

```php
function f(string $s, bool $b): void {
    $b->nope();          // Cannot call method nope() on bool
    $c = $s . 'x';
    $c->nope();          // nothing; Cannot call method nope() on non-falsy-string
}
```

`PhpType::is_primitive_scalar` (`src/php_type/predicates.rs`) knows only the
native type names, so `resolve_subject_outcome` answers `Untyped` for a
`non-falsy-string`, a `numeric-string` or a `non-empty-string`. A `::` access
on one has to stay unreported, as it may hold a class name.

### B1239. A ternary or `??` used directly as a receiver is typed as one branch

**Impact: Medium · Complexity: Medium**

```php
function f(bool $c, ?A $a, B $b): void {
    ($c ? new A() : $b)->onB();  // Method A::onB() not found; should be A|B
    ($a ?? $b)->onB();           // the same
    $x = $a ?? $b;
    $x->onB();                   // checked against both
}
```

`lower_either` (`src/symbol_map/extraction/subject_text.rs`) keeps the first
operand that has a subject, so a member only the other one has is reported as
missing, and completion does not offer it. The text a call argument carries
already keeps both operands, and `branch_expression_type` types it, so
`SubjectExpr::Operator` can hold these expressions too. An operand that is a
plain variable has to keep its narrowing.

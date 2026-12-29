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

### B1240. A `match` or anonymous class in a receiver's ternary or `??` is left out

**Impact: Low · Complexity: Medium**

```php
function f(bool $c, ?A $a, B $b): void {
    ($c ? $b : match (true) { default => $a })->onA(); // Method B::onA() not found; should be A|B
    ($c ? $b : new class { public function anon(): void {} })->anon(); // the same
    $x = $c ? $b : match (true) { default => $a };
    $x->onA();                                         // checked against both
}
```

The subject text has no form for a `match` or an anonymous class, so
`lower_branches` (`src/symbol_map/extraction/subject_text.rs`) lets the other
operand stand for the whole expression. A `match` that is the receiver itself
(`(match (true) { … })->onA()`) has no subject at all, so its members are
neither checked nor completed.

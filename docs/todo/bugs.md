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

### B1235. An untyped property is checked as if the first thing assigned to it were its declaration

**Impact: Medium · Complexity: Medium**

```php
class Router {
    public $current;
    public function start(Mailer $mailer): void { $this->current = $mailer; }
    public function swap(): void { $this->current = $this->courier(); }
    private function courier(): Courier { return new Courier(); }
    public function run(): void { $this->current->post(); }
}
```

`swap()` reports "Property Router::$current expects Mailer, got Courier" and
`run()` reports "Method Mailer::post() not found". PHP accepts both: the
property declares no type.

`infer_assigned_property_types` (`src/parser/classes/properties.rs`) reads
only `new Foo`, a typed parameter, and an array literal at parse time, and
stores what it finds as the property's `type_hint`. Nothing after that can
tell the guess from a declaration, so the type-mismatch check enforces it,
and a read stops at it instead of asking `property_assignments.rs` for every
class the property is assigned. The guess has to be marked as one, so that
no check enforces it and a read joins it with what the other methods assign.
See also T74 in [type-inference.md](type-inference.md).

### B1236. The result of object arithmetic has a type but no class

**Impact: Low · Complexity: Low**

```php
class Invoice {
    public $total;
    public function sum(GMP $net, GMP $tax): void {
        $sum = $net + $tax;
        $sum->nope();        // nothing; Method GMP::nope() not found
        $this->total = $sum;
    }
    public function run(): void { $this->total->nope(); } // the same
}
```

`$sum` is typed `GMP` (passing it to an `int` parameter reports "got GMP"),
but the arithmetic result (`rhs_resolution/arithmetic.rs`) is a bare type
with no class loaded for it, unlike `$net`. An untyped property assigned one
gets nothing at all, since `property_assignments.rs` keeps only values that
have a class.

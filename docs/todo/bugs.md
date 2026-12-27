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

### B1200. A property read after a call keeps the type of its first use when the call's receiver is reassigned

**Impact: Low · Complexity: Medium**

```php
final class A { public A $self; public function mk(): A { return $this; } }
final class B { public B $self; public function mk(): B { return $this; }
                public function b(): void {} }

$this->v = new B();
$this->v->mk()->self->b();
$this->v = new A();
$this->v->mk()->self->b(); // not reported: `A` has no `b()`
```

`LinkCaching::of()` in `src/type_engine/resolver/chain_keys.rs` shares a
property link across positions when there is a call below it, but the paths
it is keyed by only cover arguments and a bare variable at the base, not the
property path the receiver starts with (`$this->v`, `$x->v`) or a call in it
that a check narrowed. Those paths have to be part of the key too, without
costing the length of the chain at every link.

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

No outstanding items.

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

### B1170. Private members of the same name in a parent and a child count as one member

**Impact: Medium · Complexity: Medium**

```php
class Base {
    private int $count = 0;
    public function a(): int { return $this->count; }
}
class Child extends Base {
    private int $count = 1;      // a different property
    public function b(): int { return $this->count; }
}
```

Find references on either `$count` lists all four places, and a rename
changes them all. PHP keeps the two apart: a private member is not
overridden, so each class's code uses its own.

**Fix:** the reference scan searches the whole class hierarchy of the
member (`src/references/member_scope.rs`). When the declaration it starts
from is private, the hierarchy is the declaring class, plus the accesses on
a subclass that `private_member_scope` maps to it, and a subclass's own
declaration is left out. When it is not private, the private declarations of
its ancestors are left out the same way.

### B1171. Go to type definition ignores the receiver's type arguments

**Impact: Low · Complexity: Low**

```php
/** @template T */
class Box {
    /** @var T */
    public $value;
}
/** @param Box<Payload> $box */
function f(Box $box): void { $box->value; }
```

Go to type definition on `value` finds nothing, or lands on the
`@template T` line when used inside `Box`, although hover shows `Payload`.

**Fix:** `resolve_member_type` in `src/definition/type_definition.rs` reads
the member from the unspecialised class. Assemble the receiver with the type
arguments it resolved to, as hover does.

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

### B1172. `namespace` completion ignores the file's place in a path repository or subproject

**Impact: Low · Complexity: Low**

In a file under a symlinked path repository (`app-modules/common/src/Models/`
mapped as `Demo\Common\`) or a monorepo subproject, completing the
`namespace` declaration does not put the namespace the folder implies
(`Demo\Common\Models`) at the top of the list. When nothing else uses that
namespace yet, it is not offered at all.

`infer_namespaces_from_path()` in
`src/completion/context/namespace_completion.rs` compares the file's path
relative to the workspace root with `Psr4Mapping::base_path` as text. The
mappings of path repositories and subprojects hold absolute paths, so they
never match.

**Fix:** join `base_path` to the workspace root before comparing, as
`psr4_mapping_for_path()` in `src/composer/psr4.rs` does.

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

### B1174. A nullable template property of an object built from an empty array accepts only `null`

**Impact: Low · Complexity: Low**

```php
/** @template T of Animal */
final class Pen {
    /** @var T|null */
    public $last;
    /** @param list<T> $animals */
    public function __construct(array $animals) {}
}

$pen = new Pen([]);
$pen->last = new Cat();   // false positive: expects null, got Cat
```

**Fix:** `T` is bound to an `OpenNever`, and `apply_substitution_to_property`
(`src/inheritance/generics.rs`) substitutes it into `T|null`, where the
union drops it. By the time `declared_property_type`
(`src/diagnostics/property_type_errors.rs`) asks what the property accepts,
only `null` is left. Parameters avoid this with `substitute_accepting()`,
but a property's one type is both what it holds and what it accepts, so
the accepted type has to be kept beside it when the two differ.

### B1175. A native parameter hint narrower than the bound type argument is not checked

**Impact: Low · Complexity: Medium**

```php
/** @template T of object */
final class Pen {
    /** @param T $animal */
    public function add(Animal $animal): void {}
}

/** @param Pen<object> $pen */
function f(Pen $pen): void { $pen->add(new Rock()); }   // not reported, a TypeError
```

**Fix:** `check_argument` (`src/diagnostics/type_errors/arguments.rs`)
compares the argument with the substituted docblock type alone. When a
template was substituted, the native hint still holds, so the argument has
to fit both. `apply_substitution_to_method` keeps the native hint for a
template an empty array bound, but only where the two compare without a
class hierarchy: `T of Animal` on a `Cat $animal` hint has the same gap.

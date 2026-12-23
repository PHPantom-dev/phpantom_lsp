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

### B1167. An assertion naming a class that cannot be loaded does not narrow to it

**Impact: Low · Complexity: Low**

```php
/** @phpstan-assert-if-true Gone $v */
function isGone(mixed $v): bool { return $v instanceof Gone; }

function f(Gone|Ink $a): void {
    if (isGone($a)) {
        $a;   // Ink, should be Gone
    }
}
```

Where `Gone` is not installed, `$a instanceof Gone` gives `Gone` in the
branch, because `include_instance_of` in
`src/type_engine/type_ops/condition_facts/class_checks.rs` narrows to an
unloadable class by name. An `@phpstan-assert` tag, and a function whose
body is the check, leave the alternatives that can be loaded instead.

**Fix:** have `apply_assertion_to_key` go through the same by-name path
when the asserted class does not load.

### B1168. A join of two classes that share a short name keeps only one

**Impact: Low-Medium · Complexity: Medium**

```php
namespace App;

if ($flag) { $x = new Pen(); } else { $x = new \Lib\Pen(); }
$x;   // App\Pen, should be App\Pen|Lib\Pen
```

`PhpType::equivalent` (`src/php_type/subtype.rs`) compares class names by
short name, so `is_subset_of` takes `App\Pen` and `Lib\Pen` for one type
and `ResolvedType::drop_subsumed_entries` drops the second at the join.
`merge.rs` in `scope_state/` also matches entries by `ClassInfo::name`
before that.

**Fix:** two names that are both qualified and differ are not equivalent.
An unqualified name matching a qualified one is what the short-name rule is
there for; check its callers for ones that still pass a name as written.
Compare FQNs in `merge.rs`.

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

### B1169. A call in a chain loses that its result is late bound

**Impact: Low · Complexity: Medium**

```php
class Gadget {
    /** @return static */
    public function fluent() {}

    public function restock(): void {
        $this->fluent()->shelf();   // receiver is Gadget, should be static(Gadget)
        $copy = $this->fluent();
        $copy->shelf();             // receiver is static(Gadget)
    }
}
```

`resolve_call_subject` in `src/type_engine/resolver/mod.rs` returns a plain
class for each call link, while a variable assigned the same call keeps
`static(Gadget)`. Hover makes up for it with `late_bound_root_classes` in
`src/hover/member.rs`, which also keeps `static` for a chain that reaches
another object of the same class (`$this->parent->shelf()`).

**Fix:** carry the late-bound type of the call's return through
`resolve_call_subject`, then remove `late_bound_root_classes` and let hover
rely on the receiver's type alone.

### B1166. `?T|null` as a callable's return type takes the `|null` into the return type

**Impact: Low · Complexity: Low (upstream in mago)**

```php
/** @param Closure(int): ?Foo|null $callback */
function f(?Closure $callback): void {}
// docblock_missing_null: Documented type Closure(int): ?Foo|null for
// $callback leaves out the null its native type ?Closure allows
```

PHPStan reads this as `(Closure(int): ?Foo)|null`, the way we already read
`Closure(int): Foo|null`. `mago-phpdoc-syntax` 1.68's
`parse_nullable_type` parses the type after `?` at full precedence, so
`?Foo|null` becomes `?(Foo|null)` and the callable's return type takes the
whole union. At the top level the two readings hold the same values; in a
callable's return position they don't. Seen in PHPStan Source's
`IssetabilityDescriptor::__construct()`.

**Fix:** upstream, parse the nullable's inner type at postfix precedence.
Until then, `convert()` in `src/php_type/parse.rs` can re-associate a
callable return type that is a nullable union: keep `?Foo` as the return
type and join the rest of the union outside the callable.

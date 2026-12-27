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

### B1196. A static property's narrowed or assigned type is ignored when its members are accessed

**Impact: Low-Medium · Complexity: Medium**

```php
final class K {
    public static A|B $s;
    public function run(): void {
        self::$s = new A();
        self::$s->b(); // not reported: `A` has no `b()`
    }
}
```

An `if (self::$s instanceof A)` around the access changes nothing either.
The forward walker keys static properties (`self::$s`), but
`resolve_target_classes` in `src/type_engine/resolver/mod.rs` answers a
`SubjectExpr::StaticAccess` from the declared type without asking the scope:
`LinkFacts::of_base()` in `chain_keys.rs` does not count one as narrowable.
Once it does, `scope_entries()` in `src/diagnostics/subject_cache.rs` has to
look static property keys up too, or accesses around a write share a result.

### B1197. A call keeps the type of its first use when a property passed to it is reassigned

**Impact: Low · Complexity: Medium**

```php
/** @template T of object
 * @param T $x
 * @return T */
function pick(object $x): object { return $x; }

$this->v = new B();
pick($this->v)->b();
$this->v = new A();
pick($this->v)->b(); // not reported: `A` has no `b()`
```

With a local variable in place of `$this->v` the last line is reported. The
chain cache tells such calls apart by the types of the variables their
arguments name, but `collect_text_local_variables()` in
`src/type_engine/subject_expr.rs` skips `$this` and takes no property paths,
so `ChainKeyMaker::key()` shares the entry across the whole class. The
discriminator has to include the paths the arguments read.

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

### B1182. A name that does not say its kind counts for every member of that name

**Impact: Low · Complexity: Medium**

Where a class has a property, a method or a constant of the same name, a
bare `@see Order::total`, `@covers Order::total` or
`#[CoversMethod(Order::class, 'total')]` is a reference to all of them
(`MemberRefKind::Either`), though go-to-definition and hover pick one.
Renaming the property `$total` therefore rewrites the attribute, which can
only mean the method (a hook is spelled `$total::get`), and a rename
started on the bare name renames every member of that name at once.

Settle an `Either` access to the one member go-to-definition picks before
the search compares kinds, and take a coverage attribute's name without a
`$` as a method.

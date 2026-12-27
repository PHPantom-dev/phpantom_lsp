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

### B1198. A class name or closure held in a static property loses its type when used

**Impact: Low · Complexity: Low**

```php
/** @var class-string<Post> */
public static string $cls = Post::class;
/** @var \Closure(): A */
public static \Closure $make;

self::$cls::nope();       // not reported: `Post` has no `nope()`
(self::$make)()->b();     // not reported: `A` has no `b()`
```

Both are reported with an instance property in place of the static one.
`resolve_property_chain_subject()` in `src/type_engine/resolver/mod.rs`
unwraps a `class-string<T>` read before `::`, and
`resolve_static_access_subject()` does not. The call of the closure needs
the same look at what an invoked `SubjectExpr::StaticAccess` holds.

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

### B1201. A check on `$this` is ignored when `$this` is passed to a call

**Impact: Low · Complexity: Low-Medium**

```php
/** @template T of object
 * @param T $x
 * @return T */
function pick(object $x): object { return $x; }

class Base {
    public function run(): void {
        if ($this instanceof Child) {
            pick($this)->nope(); // reported on `Base`, not on `Child`
        }
    }
}
class Child extends Base {}
```

With `$t = $this` checked and passed instead, the call returns the checked
type, and `$this->nope()` in the same place reads the check too. But
`resolve_arg_text_to_type()` in
`src/type_engine/call_resolution/arg_text_types.rs` answers a `$this`
argument with the enclosing class without asking the scope.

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

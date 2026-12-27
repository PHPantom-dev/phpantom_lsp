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

## Array types

### B1199. An element of a property reads as declared after the property is assigned an array

**Impact: Low · Complexity: Medium**

```php
/** @var array<A|B> */
public array $rows = [];

$this->rows = [new A()];
$this->rows[0]->b(); // not reported: `A` has no `b()`
```

With a local variable the last line is reported. A static property behaves
like the instance one. `resolve_array_access_subject()` in
`src/type_engine/resolver/array_access_subject.rs` asks the scope for the
element's own key and then walks the brackets through the property's declared
type, without asking the scope what the property itself holds.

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

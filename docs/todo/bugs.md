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

### B1112. A conditional type as a callable's parameter type does not parse

**Impact: Low · Complexity: Low (upstream in mago)**

```php
/** @return \Closure($value is null ? int : string): void */
function makeConditional(?string $value): \Closure {}

$conditional = makeConditional(null);   // `Closure`, should be `Closure(int): void`
```

`mago-phpdoc-syntax` 1.66 reads a callable parameter that starts
with a variable as an untyped named parameter (`callable($x)`), so the
conditional's `is` comes where it expects `,` or `)` and the whole type
fails to parse. 1.64 parsed it as a conditional type.

**Fix:** in `parse_callable_type_specifications`
(`mago-phpdoc-syntax/src/parser/internal/type/callable.rs`), treat a leading
variable as the parameter's name only when the token after it is `,`, `)` or
`=`, and parse a type otherwise. Upstream, then bump. The ported Psalm
fixture `tests/psalm_assertions/callable.php` marks it with this entry's
title.

## Standard-library return types

No outstanding items.

## Narrowing

### B1111. A loose or non-string comparison of `$x ?? <fallback>` does not narrow `$x`

**Impact: Low · Complexity: Low**

```php
function foo(?string $x) {
    if (($x ?? '') == '') { return null; }
    $x;   // string|null, should be non-empty-string
}
function bar(?int $i) {
    if (($i ?? 0) > 0) { $i; }   // int|null, should be int<1, max>
}
```

A strict `===` or `!==` between `$x ?? ''` and a string rules out the
fallback and so `null`, but the same comparison written with `==`, `!=`, a
relational operator, or against an `int`, `bool` or object fallback (or an
offset or nullsafe read on the left) leaves `$x` as it was. Apply the
narrowing for every comparison whose outcome the fallback cannot satisfy.
PHPStan's `bug-15748.php` (`tests/PHPStan/Analyser/nsrt/`) is the spec and
ports once this is fixed.

## Array types

### B1102. An array appended to itself under a condition hangs analysis

**Impact: Medium · Complexity: Medium**

```php
$row = [1];
if (rand()) { $row[] = $row; }
if (rand()) { $row[] = $row; }
// … repeated
```

Each conditional self-append nests the previous type inside the new one
and unions it with the old, so the type grows exponentially, and something
that walks or compares it grows faster still. On a debug build, `analyze`
takes 0.16s for six such statements, 1.3s for eight and 118s for ten, and
PHPStan's 18-statement benchmark (`tests/bench/data/bug-6948.php`) does
not finish. PHPStan bounds the nesting depth of a constant array it builds;
find which step goes superexponential first (the union, the shape's
printing, or a comparison that re-walks it) and fix that rather than
capping the depth to hide it.

## Enums

### B1103. A `match` over a large enum hangs analysis

**Impact: Medium · Complexity: Medium**

PHPStan's benchmark `tests/bench/data/bug-11263.php`, a backed enum of
about 400 cases with methods that `match ($this)` or `match ($case)`
against long lists of its cases, does not finish analysing within two
minutes on a debug build. Each arm most likely narrows the subject by
removing the cases it lists from the remaining union, re-resolving or
re-comparing the full case list each time; find the step that is
quadratic or worse in the number of cases and arms and make the narrowing
incremental.

## Laravel

### B1113. A many-to-many relation's models lack the pivot accessor outside `get()`

**Impact: Medium · Complexity: Medium**

```php
$user->roles;                                      // RoleCollection<int, Role>, should be RoleCollection<int, Role&object{pivot: Pivot}>
$user->roles()->each(function ($role) {});         // $role: Role, should be Role&object{pivot: Pivot}
$user->posts()->chunk(10, function ($posts) {});   // $posts: Collection<int, Post>, should hold Post&object{pivot: Pivot}
```

The models a `BelongsToMany` or `MorphToMany` relation hands back carry
the pivot under its accessor (`pivot`, or the name `as()` gives it), and
the relation's `get()` says so through its result type. The property the
relation adds is built from the related model alone, and the relation's
own `chunk()`, `each()` and their kin state no callback types, so they
take the builder's, which knows nothing of the pivot. Both should hand out
the relation's result type. Depends on a template in an object-shape key
being substituted (see `type-inference.md`). Marked ``// SKIP: a
many-to-many relation's models lack the pivot accessor outside `get()` ``
in `tests/larastan/`.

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

## Miscellaneous

No outstanding items.

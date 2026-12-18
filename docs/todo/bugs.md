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

**Fix:** submitted upstream as
[carthage-software/mago#3112](https://github.com/carthage-software/mago/pull/3112).
Once a release includes it, bump the mago pins and drop the SKIP on the
ported Psalm fixture `tests/psalm_assertions/callable.php`, which marks it
with this entry's title and passes against the patched parser.

## Standard-library return types

No outstanding items.

## Narrowing

### B1155. An expression read in place misses what the walk knows about it

**Impact: Medium · Complexity: Medium**

```php
function f(string $path): void {
    if (is_readable($path)) {
        is_readable($path);   // in place: `bool`; assigned to a variable: `true`
    }
}
```

`Backend::expression_type_at` resolves the expression with the generic
resolver, reading each variable in it at its own position, while an
assignment resolves its right-hand side inside the walk, against the
scope the walk reached. So what the walk records about an expression
rather than a variable (a call a condition proved, here) is missing in
place. A `void` call also reads as `void` in place and as `null` once
assigned. Reading every `assertType()` expression in place instead of
through an assigned variable shows the size of it: 634 assertions in 169
files of the ported suites come out differently, which is why the
assertion runner still assigns to a variable.

### B1159. `instanceof` on an entry keeps the shapes whose entry cannot be an object

**Impact: Low · Complexity: Low**

```php
/** @param array{0: string}|array{0: Foo} $items */
function f(array $items): void {
    if ($items[0] instanceof Foo) {
        $items;   // `array{0: string}|array{0: Foo}`, should be `array{0: Foo}`
    }
}
```

The shapes of a union are only told apart when the check and the entry
are both scalars, so a class check never drops a shape whose entry is a
string. A variable key (`$items[$i]`) does not reach the shapes at all.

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

## Miscellaneous

No outstanding items.

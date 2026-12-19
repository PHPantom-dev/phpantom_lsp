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

No outstanding items.

## Array types

### B1161. `[&$x] = $list` does not bind `$x` to the element

**Impact: Low · Complexity: Medium**

```php
/** @param array{int} $list */
function f(array $list): void {
    [&$x] = $list;
    $x = 'a';
    $list;   // array{int}, should be array{'a'}
}
```

A by-reference destructuring gives `$x` the element's type but does not
record the binding, so a write through `$x` never reaches the array. `$e =
&$list[0]` and `$a = [&$x]` both record it (`RefTarget::Element`); the
destructuring path in `bind_destructured_pattern` needs the same, with the
element keys built the way the array-literal path builds them.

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

### B1113. A class that cannot be loaded is shown with a leading backslash

**Impact: Low · Complexity: Low**

```php
namespace N { final class H {}
  final class Ops { /** @param array<string, H> $a */ public static function f(array $a): void {} } }
namespace {
    function g(bool $c): void {
        $o = $c ? new \N\H() : new \Missing\B();
        \N\Ops::f(['a' => $o]);
        // got array{a: N\H|\Missing\B}
    }
}
```

A class written fully qualified in `new` that no loader finds keeps the
backslash it was written with, so the diagnostic prints `N\H` and
`\Missing\B` side by side. A loaded class is printed without one.
The name is already resolved by then, so it should be stored as the bare
FQN whether or not the class loads. Seen on phpstan-src's
`turbo-ext/tests/smoke.php`, whose `\PHPStanTurbo\…` classes come from a
C extension.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.

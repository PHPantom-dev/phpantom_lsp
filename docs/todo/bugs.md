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

### B1113. A type check or `in_array` on `$x ?? <fallback>` does not narrow `$x`

**Impact: Low · Complexity: Low**

```php
function foo(?string $x, int|string|null $z) {
    if (is_callable($x ?? 1)) { $x; }                     // string|null, should be callable-string
    if (!is_array($z ?? [])) { $z; }                      // int|string|null, should be int|string
    if (!in_array($x ?? '', ['', 'foo'], true)) { $x; }  // string|null, should be non-empty-string
}
```

A comparison of `$x ?? <fallback>` against a value narrows `$x` when the
fallback cannot give the branch's outcome (the condition is narrowed as if
written against `$x`, which is also not `null`). A type check or an
`in_array` whose argument is the coalesce does not: decide the check on the
fallback the same way, in `cond_narrowing/coalesce_comparison.rs`. The
ported `tests/phpstan_nsrt/bug-15748.php` marks the four cases with this
entry's title.

### B1114. Checking a value assigned from `$x ?? <fallback>` does not narrow `$x`

**Impact: Low · Complexity: Medium**

```php
function foo(?string $x, bool $c) {
    $w = $x ?? '';
    if ($w !== '') { $x; }   // string|null, should be non-empty-string
    $u = $c ? '' : ($x ?? '');
    if ($u !== '') { $x; }   // string|null, should be non-empty-string
}
```

Written directly as `($x ?? '') !== ''` the check narrows `$x`, but once the
coalesce is stored in a variable the check narrows only that variable. The
assignment has to remember that `$w` is the fallback only where `$x` is
unset or `null`, the way PHPStan's conditional expression holders do. The
ported `tests/phpstan_nsrt/bug-15748.php` marks the ternary case with this
entry's title.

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

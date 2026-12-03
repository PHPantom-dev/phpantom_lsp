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

### B972. `array_search()` with a literal needle on a constant array is not folded

**Impact: Low · Complexity: Low**

```php
array_search('c', ['a', 'b', 'c'], $strict); // int|false, should be 2
```

**Fix:** when the haystack is a shape of literals and the needle a literal,
return the matching key (or `false` when none can match). The case is the
`// SKIP B972` line in `tests/phpstan_nsrt/bug-7809.php`.

### B975. `strtok('', …)` is not `false`

**Impact: Low · Complexity: Low**

```php
strtok('', ' '); // string|false, should be false
```

**Fix:** fold `strtok()` on an empty literal string to `false`. The case is
the `// SKIP B975` line in `tests/phpstan_nsrt/bug-3981.php`.

### B976. `array_filter()` without a callback keeps the falsy values of an integer range

**Impact: Low · Complexity: Low**

```php
array_filter(['test' => rand(0, 1)]); // array{test?: int<0, 1>}, should be array{test?: 1}
implode(', ', array_filter(['test' => rand(0, 1)])); // should be ''|'1'
```

Literal falsy values are dropped, but a range that includes `0` is kept
whole.

**Fix:** remove `0` from an integer range (and the matching values from
other refinements) when filtering by truthiness. The cases are the
`// SKIP B976` lines in `tests/phpstan_nsrt/bug-6715.php`.

## Narrowing

### B971. An early return on two nullable variables is forgotten once a later branch assigns one from the other

**Impact: Low · Complexity: Medium**

```php
/**
 * @param int|null $u
 * @param int|null $a
 */
function baz($u = null, $a = null) {
    if (is_null($u) && is_null($a)) {
        return;
    }
    if ($u !== null) {
        $a = $u;
    } elseif ($a !== null) {
        $u = $a;
    }
    // $u is int|null, should be int
}
```

The early return proves that at least one of the two is set, but that fact
is not kept as a relation between them, so the branch that copies one into
the other cannot use it.

**Fix:** remember the negated `&&` of two null checks as a disjunction the
later checks can resolve. The case is the `// SKIP B971` line in
`tests/phpstan_nsrt/bug-4695.php`.

## Array types

### B973. An array grown by appends in a loop under a size guard stays a union of shapes

**Impact: Low · Complexity: Medium**

```php
$items = [];
foreach ([1, 2, 3, 4, 5] as $entry) {
    if (isset($items)) {
        if (count($items) > 2) {
            $items = null;
        } else {
            $items[] = $entry;
        }
    }
}
// null|array{5}|array{4, 5}|array{3, 4|5, 2?: 5}|..., should be non-empty-list<1|2|3|4|5>|null
```

The loop's fixed point keeps one shape per iteration instead of
generalising the appended array to a list once the shapes stop converging.

**Fix:** generalise a shape grown by appends in a loop to a list of the
appended values. The case is the `// SKIP B973` line in
`tests/phpstan_nsrt/bug-9753.php`.

## Laravel

No outstanding items.

## Blade

No outstanding items.

## Templates

### B974. `new ArrayObject()` with no argument does not bind its templates to `never`

**Impact: Low · Complexity: Low**

```php
new \ArrayObject();   // ArrayObject<mixed, mixed>, should be ArrayObject<never, never>
new \ArrayObject([]); // already ArrayObject<never, never>
```

The constructor's `$array = []` default is not used to bind the templates
when the argument is omitted.

**Fix:** bind templates from a parameter's default value when its argument
is left out. The case is the `// SKIP B974` line in
`tests/phpstan_nsrt/native-reflection-default-values.php`.

## Framework names in strings

No outstanding items.

## Name resolution

### B977. A caught class that does not exist is not intersected with `Throwable`

**Impact: Low · Complexity: Low**

```php
try {
    doSomething();
} catch (\AnotherException $e) {   // neither class is declared anywhere
} catch (\YetAnotherException $e) {
}
// $e is AnotherException|YetAnotherException, should be (AnotherException&Throwable)|(Throwable&YetAnotherException)
```

Whatever a `catch` binds is a `Throwable`, so a caught name that is not
known to extend it should be read as its intersection with `Throwable`.

**Fix:** intersect the catch types the loader cannot prove to be
`Throwable` with it. The case is the `// SKIP B977` line in
`tests/phpstan_nsrt/if.php`.

## Code actions

No outstanding items.

## Miscellaneous

No outstanding items.

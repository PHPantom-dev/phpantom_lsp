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

### B1144. A static property written inside a package, or by the running method itself, can keep its narrowing

**Impact: Low · Complexity: Medium**

```php
class Registry {
    private static ?string $name = null;
    public function __construct(private Loader $loader) {
        $loader->registry = $this;
    }
    public function load(): void {
        self::$name = 'set';
        $this->loader->run();   // calls `$this->registry->load()`
        self::$name;            // `'set'`, should be `?string`
    }
}
```

A call forgets the static properties written by the bodies it runs,
however many objects away, with two exceptions. The calls an installed
package's bodies make on objects are not followed. Nor is a call on an
object when the property is private, only the method being read writes it,
and the call is not given `$this`, as here, where the object got it
earlier (`written_elsewhere` in
`type_engine/call_resolution/static_writes.rs`).

Both are left out for their cost: each body followed is walked once per
project, which the first file to reach them pays for. Following them
changed no diagnostic in the sample projects and made the first check of
a file that writes static properties up to half again as slow.

### B1145. A check on a key of a nested array does not reach the outer shape

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @param array{a: array{b?: string}} $data */
function f(array $data): void {
    if (isset($data['a']['b'])) {
        $data;   // `array{a: array{b?: string}}`, should be `array{a: array{b: string}}`
    }
}
```

`$data['a']['b']` itself is narrowed, but the array it is read from is not.
The same goes for `!empty()`, a failed `empty()`, a plain truthy test and
`is_string()`. `write_offset_into_enclosing_shapes` in
`forward_walk/cond_narrowing/assertions.rs` carries such a proof outward
and serves assertions and `array_key_exists()` already.

## Array types

### B1141. Conditional literal-key array writes are slow again

**Impact: Medium · Complexity: Medium**

```php
$data = [];
if ($flag) { $data['k0'] = 0; }
if ($flag) { $data['k1'] = 1; }
// … 300 of these
```

The diagnostic pass over 300 such writes takes 9 to 10 s on a debug build,
where it measured about 1 s when the proofs these writes leave behind were
bounded. `diag_timing::conditional_array_writes_stay_bounded` fails its 8 s
budget, also when run on its own.

### B1115. A ternary between shapes holding an `int` and a `float` keeps only the `float`

**Impact: Medium · Complexity: Low**

```php
$a = $b ? ['v' => 1] : ['v' => $f];   // `array{v: float}`, should be `array{v: 1}|array{v: float}`
```

Merging the two shapes folds the `int` value into the `float` one as if
an `int` were a `float`. PHPStan keeps both. Found by mir's
`covered_arrays_fold_in_unions.phpt` (`tests/mir/flow/`).

### B1116. A variable a loop wraps in an array on every pass stalls analysis or loses depth

**Impact: Medium · Complexity: Medium**

```php
$s = 0;
foreach ($xs as $x) { $s = [$s];
    foreach ($xs as $x) { $s = [$s];
        foreach ($xs as $x) { $s = [$s];
            foreach ($xs as $x) { $s = [$s];
                foreach ($xs as $x) { if (rand(0, 1)) { break; } $s = [$s]; }
}}}}
```

With every level of a loop nest wrapping the variable, analysis time
explodes with the depth: on a debug build, `analyze` takes 0.2s at four
levels, 6.8s at five and more than two minutes at six. A single loop, or
nested loops that wrap only in the innermost one, settle on a recursive
type quickly. Separately, a loop that wraps the variable in one of two
different arrays (`if ($x) { $s = [$s]; continue; } $s = ['k' => $s];`)
stops after a few passes with the depth those passes reached, which leaves
out deeper values the loop can build; it should end on a recursive or a
widened type. Found by mir's `recursive_shape_in_nested_loops_widens.phpt`
and `loop_continue_states_reset_each_pass.phpt` (`tests/mir/flow/`); the
stalling functions are skipped there.

### B1131. A `null`, `true` or float array key is not cast to the key PHP stores

**Impact: Low · Complexity: Low**

```php
$arr = [];
$arr[null] = 1;                        // `non-empty-array<string, 1>`, should be `array{'': 1}`
[true => $v] = [1 => 'x', 0 => 'y'];   // nothing, should be `'x'`
```

PHP stores `null` as `''`, a bool as `0` or `1` and a float as its
truncated int. A write or a destructuring with such a key should use the
key PHP stores; a `bool` key gives `0|1`. Found by mir's
`destructure_bool_float_null_key.phpt` and
`array_key_bool_float_null_coercion.phpt`.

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

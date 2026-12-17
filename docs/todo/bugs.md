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

### B1144. A static property written more than one object away keeps its narrowing

**Impact: Low · Complexity: High**

```php
class Store {
    public static ?string $value = null;
    public function clear(): void { self::$value = null; }
}
class Box {
    public function __construct(private Store $store) {}
    public function reset(): void { $this->store->clear(); }
}
class Shelf {
    public function __construct(private Box $box) {}
    public function reset(): void { $this->box->reset(); }
}

Store::$value = 'set';
$shelf->reset();
Store::$value;            // `'set'`, should be `?string`
```

A call forgets the static properties written by the bodies it runs, and
by the methods those call on other objects, but not by what such a method
calls on an object in turn (`OBJECT_HOPS` in
`type_engine/call_resolution/static_writes.rs`). The bodies of installed
packages are not followed through objects at all, and neither is anything
when the property is private and only the method being read writes it.
Finding the class of an object takes a walk of the body, and every file
repeats the walks: following every object raised the CPU time of
analyzing phpstan-src by 63% and Moodle by 31%. Following further needs the
calls each body makes kept across files, or a way to tell which methods
can reach a write before walking them.

### B1142. A failed `empty()` on a key does not make the key required

**Impact: Low-Medium · Complexity: Medium**

```php
/** @param array{name?: string} $data */
function f(array $data): void {
    if (empty($data['name'])) {
        return;
    }
    $data;   // `array{name?: string}`, should be `array{name: non-falsy-string}`
}
```

`!empty($data['name'])` makes the key required in the branch it guards,
but the code past an `empty()` guard clause, or the `else` of an `if
(empty(…))`, only narrows the entry it read. Writing the key into the
array there makes the branches join as `array|array{id: non-empty-mixed,
...}` for a plain `array` (`$_GET` in PHPStan's `superglobals.php`), since
an open array that holds the key is not folded back into the array it
came from.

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

### B1135. A global class extending a facade turns off the facade's string keys

**Impact: Medium · Complexity: Low**

```php
// _ide_helper.php, or any file that declares the global alias itself
class Cache extends \Illuminate\Support\Facades\Cache {}

// elsewhere
Cache::store('redis'); // no completion, go-to-definition or diagnostic
```

A bare `Cache::`, `Route::`, `Config::` (every name
`StringKeyDependency::root_facade` lists) keeps its string-key span
dormant while any global class of that name is indexed
(`string_key_dependency_exists` in `src/laravel/publish_candidates.rs`
only asks whether the class exists). A global class that extends the
facade still forwards every static call to it, so the span should stay
active. Route discovery already makes this distinction
(`FacadeShadows` in `laravel/virtual_members/route_names/traversal.rs`);
the dormant-span check should ask the same question.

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

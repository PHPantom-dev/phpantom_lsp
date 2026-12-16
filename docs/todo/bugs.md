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

### B1123. A call through a closure, a dynamic name or a static method keeps property narrowing it could change

**Impact: Low-Medium · Complexity: Medium**

```php
$this->state = 'set';
$fn($h);                  // an unknown closure
$this->state;             // `'set'`, should be `string|null`

Box::$value = 'set';
Box::reset();             // a static method that may set `Box::$value = null`
Box::$value;              // `'set'`, should be `'set'|null`
```

A void method on `$this` drops what was narrowed about `$this`'s
properties, but a call through a closure variable, an arrow function that
writes a captured object's property, a method called by a dynamic name,
and a static method that writes a static property all leave the narrowing
in place. Found by mir's `property_narrowing_invalidation/` cases.

### B1127. An assertion about an array key makes the array `never`

**Impact: Medium · Complexity: Medium**

```php
/** @psalm-assert-if-true string $config['status'] */
function hasStatus(array $config): bool {}

/** @param array{status?: string} $c */
function f(array $c): void {
    if (hasStatus($c)) { $c; }   // `never`, should be `array{status: string}`
}
```

An `@psalm-assert`, `-assert-if-true` or `-assert-if-false` whose target
is an array element (`$arr['k']`, `$arr['a']['b']`) wipes out the whole
argument instead of narrowing that key, for function, method and static
calls alike. Found by six mir cases in `tests/mir/type_check_mismatch/`.

### B1128. `!array_key_exists()` drops a shape in which the key is optional

**Impact: Medium · Complexity: Low**

```php
/** @param array{a?: int, type: string}|array{type: string, b: string} $arr */
function f(array $arr): void {
    if (!array_key_exists('a', $arr)) {
        $arr;   // `array{type: string, b: string}`, should be `array{type: string}|array{type: string, b: string}`
    }
}
```

A shape whose key is optional can lack it, so it should stay, without the
key. Found by mir's `array_key_exists_false_branch_narrows_union.phpt`.

### B1129. A check on a key of an array property does not narrow the property

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @var array{name?: string} */
public array $data;

if (!empty($this->data['name'])) {
    $this->data;   // `array{name?: string}`, should be `array{name: non-falsy-string}`
}
```

`isset()`, `empty()` and `array_key_exists()` on a key of a local array
narrow the array; on a property's or static property's array they do not.
Found by mir's two `isset_empty_array_key_exists_shape_key_on_*_base.phpt`.

### B1130. `method_exists()` and `property_exists()` do not narrow their subject

**Impact: Low · Complexity: Low**

```php
function f(mixed $x, int|Foo $y): void {
    if (method_exists($x, 'bar')) { $x; }    // `mixed`, should be `object|string`
    if (!method_exists($y, 'bar')) { $y; }   // `int|Foo`, should be `Foo`
}
```

Both accept only an object or a class name (anything else is a
`TypeError`), so a call that returns proves the subject is one: `mixed`
becomes `object|string` and a `scalar` becomes `string`. Found by five mir
cases in `tests/mir/type_check_mismatch/`.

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

### B1119. A template is confused with a parent's template or a class of the same name

**Impact: Medium · Complexity: Medium**

```php
/** @template T */
class Box implements Iterator { /** @return T */ public function current(): mixed {} /* … */ }

/**
 * @template T
 * @extends Box<int>
 */
class Wrapper extends Box {}

/** @param Wrapper<string> $w */
function f(Wrapper $w): void {
    foreach ($w as $v) { $v; }   // `string`, should be `int`
}
```

`Box::current()`'s `T` is `Box`'s template, bound to `int` by the
`@extends`; it is read as `Wrapper`'s `T`. Likewise a native return type
naming a class `T` declared beside a class with a template `T`
(`public function make(): T`) is substituted as the template. Templates
need to be identified by their declaring class, not by name. Found by
mir's `foreach_template_binding_collision_by_owner.phpt` and
`known_limitation_native_return_type_collides_with_template_name.phpt`.

### B1121. A `@param-out` naming a template or `static` is not substituted

**Impact: Medium · Complexity: Low-Medium**

```php
/**
 * @template T
 * @param T $in
 * @param-out T $out
 */
function copy($in, mixed &$out): void {}

copy(42, $result);
$result;   // nothing, should be `int`
```

A `@param-out` type that names the function's or method's own template,
the class template of the receiver or of a static factory, or `static`
reaches the caller unsubstituted: the variable gets no type, or `static`.
Found by six mir cases in `tests/mir/param_out/`.

### B1134. A static method does not bind its class's templates from its arguments

**Impact: Medium · Complexity: Medium**

```php
/** @template T */
class Box {
    /** @param T $v @return static<T> */
    public static function make($v) { return new static(); }
}

Box::make('x');   // `Box<mixed>`, should be `Box<string>`
```

A class `@template` that a static method's parameters name is bound only
from a receiver, which a static call does not have, so it stays unbound
in the return type and in a `@psalm-self-out` type. PHPStan and Psalm
infer it from the arguments, as for a method's own templates. Found by
two mir cases in `tests/mir/self_out/` that reach a self-out through
`static::`.

## Framework names in strings

No outstanding items.

## Name resolution

### B1133. A real class shipped inside a stub package is not found

**Impact: Low · Complexity: Low**

`jetbrains/phpstorm-stubs` is recognised as a stub package, so its
declarations describe PHP itself. It also ships one ordinary class,
`JetBrains\PHPStormStub\PhpStormStubsMap`, which Composer loads through
its `files` autoload. That class is reported as not found
(`unknown_class`, then `unresolved_member_access` on its constants), as in
PHPStan's `tests/PHPStan/Reflection/ReflectionProviderGoldenTest.php`.
A run can still find it by accident when an unrelated lookup parses its
file first, so the result depends on what else was analysed. A class a stub package's Composer autoload
declares should be indexed as ordinary vendor code.

### B1137. A function declared below an unclosed string is not found

**Impact: Low-Medium · Complexity: Medium**

```php
$x = later();
$x['          // no completion: `later()` is unknown

/** @return array{after: string} */
function later(): array { return []; }
```

The string left open at the cursor swallows the rest of the file, so the
parse that follows the keystroke drops every function declared below it
from the index. Completion and signature help recover the classes by
re-parsing a patched copy of the file (`Backend::with_reparsed_classes`),
but the function loader still reads the index. The same goes for indexing
the call directly (`later()['`). An editor that closes the quote itself
does not run into it.

**Fix:** let a re-parsed `FileContext` carry the functions its patched
copy declares as well, and have `function_loader` read those before the
index.

### B1140. The workspace scanner misses or truncates PHP declarations

**Impact: High · Complexity: Medium**

The fast scan in `src/classmap_scanner/lexer.rs` can put a declaration
under a name no file declares. Before the full parse, a lookup can then
miss the right file or pick the wrong one.

| PHP | Expected | Found by `find_symbols` |
| --- | --- | --- |
| `namespace Café; class Démo {}` | `Café\Démo` | `Caf\D` |
| `NAMESPACE Shop; class Product {}` | `Shop\Product` | `Product` |
| `CLASS Example {}` | `Example` | Nothing |
| `class/**/Commented {}` | `Commented` | Nothing |
| `function &getRef() {}` | `getRef` | Nothing |
| `const A = 1, B = 2;` | `A` and `B` | `A` |

Check the keyword prefilter as well as the lexer. Compare the names with
the parser across the class, header and full scans where applicable.
Include a file declaring the truncated name to catch false matches.
Measure the cost on a cold workspace scan.

## Code actions

No outstanding items.

## Miscellaneous

### B1138. An older resource scan can overwrite a newer edit

**Impact: High · Complexity: Medium**

A race found by inspection, still to reproduce. In
`src/backend/documents.rs` a background resource scan checks the open
buffer before it starts. While it scans a large Twig, XML or YAML file,
a later edit can finish first. The older scan can then replace the
framework entries, symbol map and references in `src/resource_index.rs`.
Closing the file and restoring the copy on disk can race the same way.

Order updates per URI across edits, saves, closes and reopens. Test with
a barrier that holds the first scan after its buffer check. Once both
updates finish, navigation and references must agree with the latest
buffer, or with the file on disk after a close.

### B1139. Concatenating relative path fragments breaks include links

**Impact: Medium · Complexity: Low-Medium**

Run this script from its own directory with a file at `lib/file.php`.
PHP loads the same file three times. Only the first expression gets a
document link.

```php
require __DIR__ . '/lib/file.php';
require __DIR__ . '/lib/' . 'file.php';
require 'lib/' . 'file.php';
```

`try_evaluate_path_expr` in `src/document_links.rs` prefixes each
relative literal with the source directory. Concatenate the fragments
first and resolve a relative result once. Check go-to-definition and
the Laravel, Symfony and Yii callers that use the same evaluator.

### B1136. A lazily built index can keep what it read before a change

**Impact: Low · Complexity: Low-Medium**

`LazyIndex::clear` (`src/lazy_index.rs`) drops the value there is, but not
one being built. When a file changes after the build has read it and before
the build is stored, the clear finds nothing, and the index built from the
old text is then kept until the next change. The Magento indexes and the
header subtypes are all built this way.

**Fix:** count the clears, and store a built value only when none happened
while it was built. Building some of them loads classes, and publishing a
PHP file clears the web API reach, so check first that no build clears its
own index, or it would never be kept.

### B1138. A by-reference argument of a callable held as a string or an array is not written back

**Impact: Low · Complexity: Low-Medium**

```php
/** @param-out Foo $out */
function fill(mixed &$out): void {}

$fn = 'fill';
$fn($a);
$a;   // no type, and reported as undefined; should be `Foo`

$method = [$filler, 'fill'];
$method($b);
$b;   // the same
```

A call through a closure, a first-class callable or an invokable object
writes its by-reference arguments. A call through a callable string or a
callable array does not, and the undefined-variable check does not see
the write either. A callable made from a string (`'fill'(...)`) and one
invoked on the spot (`(fill(...))($a)`) give the variable its type but
still report it as undefined.

**Fix:** have `apply_callable_by_ref_types` (`forward_walk/by_ref.rs`)
find the function or method such a value names and write back through
`seed_by_ref_parameters`, and have `resolve_invoked_value_callable`
(`call_resolution/callable_target.rs`) answer with the same parameters.

### B1139. A variable first mentioned as a reference in an array is reported as undefined

**Impact: Low · Complexity: Low**

```php
call_user_func_array(fill(...), [&$result]);
```

Taking a reference to a variable that does not exist creates it, holding
`null`, so `$result` is defined here. The undefined-variable check
(`scope_collector/collector.rs`) records the array entry as a plain read.

### B1140. A variable defined by a named by-reference argument is reported as undefined

**Impact: Low-Medium · Complexity: Low**

```php
function fill(int $n, ?string &$out): void { $out = 'a'; }

fill(out: $result, n: 1);
echo $result;   // reported as undefined
```

The variable has its type, but `resolve_by_ref_positions`
(`diagnostics/undefined_variables/mod.rs`) answers with parameter
positions, which the scope collector compares with argument positions. A
named argument in another position is then read as an ordinary argument,
and one written in the by-reference position as a write.

**Fix:** answer with the parameters' names as well, and match a named
argument by name.

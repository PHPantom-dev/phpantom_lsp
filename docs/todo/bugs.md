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

### B971. mago-names recurses once per operator of a long operator chain

**Impact: Low-Medium · Complexity: Medium (upstream in mago)**

```php
<?php return 'a' . 'a' . 'a' /* … 75,000 operands … */;
```

mago's parser builds a left-associative chain in a loop, so nothing bounds
how deep its left spine nests, but mago-syntax's generated walker visits a
`Binary` by recursing into its `lhs`: one stack frame per operator, and the
same per link of a fluent chain through a `MethodCall`'s `object`.
`NameResolver::resolve` uses that walker on every file. `ast_index_update_from`
(`src/parser/index_update.rs`) runs it on each parse, and about 35 other
modules, mostly framework scanners, run it again on the files they read
(`with_parsed` in `src/virtual_members/laravel/aliases.rs` is where a Laravel
project's `config/app.php` overflows first). PHPantom's own `Walker` impls
already loop over an operator chain's left spine (`src/ast_walk.rs`), so for
operator chains this is the only recursion that is left.

A release build spends 144 bytes per operator on x86_64 Linux, so `analyze`
aborts with a stack overflow between 50,000 and 75,000 operands, in a plain
project and a Laravel one alike. A debug build spends 384 bytes, so the
20,000-operand chains in `tests/integration/crash_sandbox.rs` take about
7.3 MiB of the 8 MiB stack: on x86_64 Linux the two
`generated_length_operator_chains_do_not_overflow*` tests pass on 7.5 MiB and
overflow on 7 MiB. Larger frames on Apple Silicon push them over, and the
`_framework_scanners` variant overflows in a debug run on macOS (reported on
#610, where the release suite passes).

**Fix:** walk a `Binary`'s left spine, and a member chain's receivers, in a
loop in mago-syntax's walker, keeping the order the recursive walk calls its
hooks in. Neither mago 1.65.1 nor its main branch does yet. Fixed on
https://github.com/AJenbo/mago/tree/syntax-overflow, not yet sent upstream;
bump once a release with it is pinned. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

### B1017. A long fluent chain overflows computing the chain's span

**Impact: Low · Complexity: Medium (upstream in mago)**

```php
<?php function f($a) { return $a->b()->b() /* … 75,000 links … */; }
```

mago-syntax's `HasSpan` for a `MethodCall` (and the other member links) joins
`object.span()` with its own end, so a span costs a stack frame per link
below it. `SpineTexts::prime` (`src/symbol_map/extraction/subject_text.rs`)
asks for the outermost link's span while extracting the symbol map, and a
debug `analyze` aborts with a stack overflow on the chain above. This is the
member-chain counterpart of the `Binary::span` cost (#575).

**Fix:** find the chain's start by looping down its receivers instead of
calling `span()` on the outermost link, the way #575 passes an operator
chain's start down, and propose an iterative `span()` upstream.

## Type comparison

No outstanding items.

## Conditional return types

### B1043. A conditional return on a template parameter keeps the tested type in its other branch

**Impact: Low-Medium · Complexity: Low**

```php
/**
 * @template T
 * @param T $result
 * @return ($result is false ? never : T)
 */
function throwOnFailure($result) {}

/** @param stdClass|false $v */
throwOnFailure($v);  // stdClass|false; should be stdClass
```

When the argument can be both, PHPStan splits it: the branch for `false`
gets the `false` half, and the other branch gets `T` bound to what is left.
PHPantom binds `T` to the whole argument in the other branch, so a
throw-on-failure wrapper never removes `false` or `null`. PHPStan's
`conditional-type-for-parameter-template.php` (`tests/phpstan_nsrt/`) is
skipped for this.

## Standard-library return types

### B1028. `max()` and `min()` read a spread literal after other arguments as one array argument

**Impact: Low · Complexity: Low**

```php
max(1, 2, ...[3, 4]);   // int|array{3, 4}; should be 1|2|3|4
min(...[1, 2, 3]);      // 1, correct: a spread on its own is unpacked
```

When the spread follows positional arguments, the min/max provider takes the
spread array as one more value instead of its entries, so an array type joins
the result. Unpack a spread literal into the argument list before comparing,
whatever its position. Psalm's `maxUnpackArrayWithNonInt`
(`tests/psalm_assertions/function_call.php`) is skipped for this.

### B1040. `array_map()` over arrays of different lengths does not pad the shorter ones with `null`

**Impact: Low · Complexity: Low**

```php
array_map(fn ($a, $b) => $b, [1, 2], [3]);  // $b is 3; should be 3|null
array_map(fn ($a, $b) => $b ?? 1, [1, 2], [3]); // list<3>; should be list<1|3>
```

With several arrays, `array_map()` runs as many times as the longest one has
entries and passes `null` for the arrays that have run out. The callback's
parameters and the result only take the arrays' own value types. PHPStan's
`bug-13217.php` (`tests/phpstan_nsrt/`) is skipped for this.

## Narrowing

### B1037. Several `@phpstan-assert-if-true` tags on one parameter are not combined

**Impact: Low · Complexity: Low**

```php
/**
 * @phpstan-assert-if-true !null $value
 * @phpstan-assert-if-true !false $value
 */
function isPresent(mixed $value): bool {}
/**
 * @phpstan-assert-if-true int $value
 * @phpstan-assert-if-true positive-int|string $value
 */
function isPositiveInt(mixed $value): bool {}

/** @param int|string|false|null $v */
if (isPresent($v)) { $v; }     // int|string|false; should be int|string
if (isPositiveInt($v)) { $v; } // never; should be int
```

A function or method can assert several things about one parameter, and the
true branch has to meet all of them. Today only one tag is applied, or the
two are combined into nothing. The false branch may keep the parameter's
whole type, which is sound. PHPStan's `assert-if-true-conjunction.php`
(`tests/phpstan_nsrt/`) is skipped for this.

## Array types

### B1039. A variable written in a loop through destructuring or a reference stops widening

**Impact: Low · Complexity: Low**

```php
$xn = 1;
while (rand(0, 1)) {
    [$xn] = [$xn + 1];
}
$xn;              // 1|2|3; should be int

$xn = 1;
$ref = &$xn;
while (rand(0, 1)) {
    $ref = $xn + 1;
}
$xn;              // 1|2|3|4; should be int
```

A loop that writes a variable with a plain assignment widens it until it
stops changing. Writes through list destructuring or a reference only get
the few passes the walker makes, so the result lists the values those
passes saw. PHPStan's `loop-generalize-written-variables.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1041. A variable put into an array by reference loses its other reference

**Impact: Low · Complexity: Low**

```php
$x = 0;
$y = &$x;
$a = [&$y];
$x = 5;
$y;               // 0; should be 5
$a;               // array{0}; should be array{5}

$x = 0;
$a = [&$x];
$b = ['k' => &$x];
$x = 5;
$a;               // array{0}; should be array{5}
```

Binding a variable into an array entry by reference drops a reference it
already had, to another variable or to another entry, so a write through
one of them misses the rest. PHPStan's `bug-15246.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1042. A heredoc or nowdoc array key is not the string it spells

**Impact: Low · Complexity: Low**

```php
if (is_array($m['test']) && $m['test']) {
    $m[<<<'NOWDOC'
        test
        NOWDOC];  // mixed; should be non-empty-array
}
```

A key written as a heredoc or nowdoc without interpolation names the same
entry as the quoted string, but it is read as an unknown key, so the
narrowing on `$m['test']` does not reach it. PHPStan's `bug-15060.php`
(`tests/phpstan_nsrt/`) is skipped for this.

### B1044. A write to an unknown key is not seen by a read of a known one, and the other way round

**Impact: Low-Medium · Complexity: Medium**

```php
/** @var array<string, string> $a */
$a["x"] = 1;
$a[str_repeat("x", rand(1, 3))] = "c";
$a["x"];          // 1; should be 'c'|1

/** @var array<string, int|string> $i */
$k = uniqid();
$i[$k] = 1;
$i["x"] = "b";
$i[$k];           // 1; should be 1|'b'
```

A key whose value is not known may be any key of its type, including one
the array already tracks. A write through it has to widen the tracked
entries it may hit, and a read through it has to include the tracked
entries written since. Psalm's `unknownKeyAssignmentForgetsTheOffsetsItMayBe`
(`tests/psalm_assertions/array_assignment.php`) is skipped for this.

## Laravel

### B1032. `#[Table(name: 'x')]` with a named argument is ignored

**Impact: Low-Medium · Complexity: Low**

```php
#[Table(name: 'event_records')]
class Event extends Model {}   // table read as `events`, not `event_records`
```

`extract_laravel_model_string_attribute`
(`src/virtual_members/laravel/model_extraction/attributes.rs`) reads the
attribute's first argument as text and needs it to start with a quote, so a
named argument never matches and the table name falls back to the
convention. The same applies to `#[Connection(name: …)]`. Read the argument
by name (`name`) or position.

### B1033. `rememberToken()` adds a non-nullable column

**Impact: Low · Complexity: Low**

```php
$table->rememberToken();   // remember_token read as string; should be ?string
```

Laravel's `Blueprint::rememberToken()` is `string('remember_token', 100)->nullable()`,
but the migration reader (`src/virtual_members/laravel/database_schema/migrations.rs`)
only makes the column nullable when the chain says so.

### B1034. `numericMorphs()` and `ulidMorphs()` add one column named after the prefix

**Impact: Low · Complexity: Low**

```php
$table->ulidMorphs('taggable');   // adds `taggable`; should add taggable_type and taggable_id
```

The migration reader handles `morphs` and `uuidMorphs` (and their nullable
forms) by adding `{name}_type` and `{name}_id`, but `numericMorphs`,
`ulidMorphs` and their nullable forms fall through to the generic column
branch, which adds a single `MIXED` column named after the argument. Add
them beside `uuidMorphs`, with `BIGINT` and `CHAR(26)` ids.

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

### B1036. A static closure held in a variable can be rebound as far as the engine knows

**Impact: Low · Complexity: Medium**

```php
$fn = static fn() => 1;
$fn->bindTo($obj);                // (Closure(): int)|null; should be null
(static fn() => 1)->bindTo($obj); // null
```

Whether a closure is static, or keeps the object of the method it was made
from, is read off the expression `bindTo()` is called on (or that
`Closure::bind()` is handed). A closure type does not record it, so once the
closure is in a variable, a property or a return value, a binding that is
known to fail gets the closure-or-`null` of a binding that may fail. The
closure signature type would have to carry how the closure is bound.

### B1045. A compound assignment used as a value is applied twice

**Impact: Low-Medium · Complexity: Low**

```php
$j = 5;
$k = ($j += 1);   // 7; should be 6
$s = 'a';
$t = ($s .= 'a'); // 'aaa'; should be 'aa'
```

The value of `$j += 1` is read from `$j` after the walker has already
applied the assignment, and then the operator is applied again. A plain
`$j += 1;` statement is right. PHPStan's
`varying-expressions-not-remembered.php` (`tests/phpstan_nsrt/`) is skipped
partly for this.

### B1038. A call that changes global state does not forget the results it changes

**Impact: Low · Complexity: Medium**

```php
if (filesize($file) === 3) {
    chmod($file, 0644);
    filesize($file);         // 3; should be int|false
}
if (ini_get('precision') === '14') {
    ini_set('precision', '10');
    ini_get('precision');    // '14'; should be string|false
}
if ($m->get('name') === 5) {
    $m->setThis('name', 10); // returns $this
    $m->get('name');         // 5; should be int
}
```

A function or method result remembered by a condition is kept until
something is known to change it. Only `clearstatcache()`, `unlink()`, the
extensions' last-error functions and `void` methods are treated that way.
The other filesystem writes (`chmod()`, `touch()`, `rename()`,
`file_put_contents()` and the rest), the setters of global state
(`ini_set()`, `date_default_timezone_set()`, `error_reporting()`,
`session_*()`, `setlocale()`, `Locale::setDefault()`,
`ReflectionClass::setStaticPropertyValue()`) and a method returning `$this`
leave stale results, and so does any call of a user function for what it
can write to a superglobal such as `$_GET`. PHPStan's
`side-effects-filesystem-writes.php`, `side-effects-global-state.php`,
`side-effects-builtin-areas.php`, `bug-15320.php` and `bug-12799.php`
(`tests/phpstan_nsrt/`) are skipped for this.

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

No outstanding items.

## Array types

No outstanding items.

## Laravel

### B984. Commands registered with `Artisan::command()` are unknown

**Impact: Medium · Complexity: Low-Medium**

```php
// routes/console.php, loaded by withRouting(commands: …)
Artisan::command('inspire', function () { … });

Artisan::call('inspire'); // Unknown command
```

Only command classes are indexed. A closure command registered in
`routes/console.php` (the stock Laravel 11 skeleton ships one) or in a
service provider is a known name, so every call of it is a false
positive. Index the first argument of `Artisan::command()` as a command
declaration, with the closure's parameters read from the signature the
string spells.

### B985. Existence checks are reported as unknown names

**Impact: Medium · Complexity: Low**

```php
if (Config::has('app.feature')) { … }      // Unknown config key
if (config()->has('app.feature')) { … }    // Unknown config key
if (Lang::has('messages.maybe')) { … }     // Unknown translation key
if (Lang::hasForLocale('messages.maybe', 'da')) { … }
if (View::exists('themes.custom')) { … }   // Unknown view
```

Asking whether a name exists is how code guards against it not existing,
so these are false positives. `Gate::has()` is already exempt (its role is
`AbilityRole::Existence` in `gates.rs`); give the other existence checks the
same role: complete and navigate the name, but never report it unknown.

### B986. References from a component class land on the tag's `/>`

**Impact: Low-Medium · Complexity: Low-Medium**

Find references on a Blade component class (or a Livewire component)
lists each `<x-card … />` use at the closing `/>` instead of the tag
name (`welcome.blade.php` 165:73 rather than column 6), so the editor
highlights the wrong text and a rename through those locations would
edit it. The span probably comes from the generated call's source map
rather than from the tag.

### B987. Go-to-definition on a gate defined by a policy method stops at `define`

**Impact: Low · Complexity: Low**

For `Gate::define('delete-post', [PostPolicy::class, 'delete'])` and the
`'PostPolicy@delete'` form, go-to-definition on `Gate::allows('delete-post')`
goes to the `define()` call, not the policy method it names.

## Blade

### B988. An echo on the same line as `@foreach` gets no completion

**Impact: Low-Medium · Complexity: Low-Medium**

```blade
@foreach([1, 2] as $n) {{ $n-> }} @endforeach
```

Completion inside the echo returns nothing (`{{ $| }}` neither), while
hover there works and the same echo on the next line completes. The
lowering of a directive and an echo sharing a line probably maps the
cursor outside the echo.

### B989. `$message` inside `@error` reads as the literal `''`

**Impact: Low · Complexity: Low**

The preprocessor writes `$message = '';` for `@error('email')`, so
`$message` hovers as `''` rather than `string`; `@session`'s `$value`
does the same. Declare them `string` instead of assigning a literal.

## Templates

### B982. `static<…>` keeps its arguments on a class that declares no templates

**Impact: Low · Complexity: Low**

```php
/**
 * @template TKey
 * @template TValue
 */
class Collection {
    /**
     * @template TMap
     * @param callable(TValue): TMap $callback
     * @return static<TKey, TMap>
     */
    public function map(callable $callback) { return $this; }
}
/** @extends Collection<int, Book> */
class BookCollection extends Collection {}

$books->map(fn (Book $b): int => $b->pages); // BookCollection<int, int>
```

`static` is the receiver's class, `BookCollection`, which takes no type
arguments, so the result should be plain `BookCollection` (PHPStan's
answer). Binding `static<TKey, TMap>` attaches the arguments to the
subclass anyway, producing a type no declaration describes. Drop them when
the class `static` resolves to declares no templates. Two cases in
`tests/phoxite/generic_collections.php` are skipped for this.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

### B983. Extract variable moves expressions out of where they are evaluated

**Impact: Medium-High · Complexity: Medium**

```php
function t($a, $b) {
    while (next($a)) {}           // $next = next($a); while ($next) {}: runs once
    if ($a) {} elseif (f($b)) {}  // $f = f($b) lands inside the if block
    if ($a) echo f($b);           // f($b) now runs when $a is false too
    $f = fn($x) => $x * 2;        // $variable = $x * 2; outside the arrow fn
    function f($x = 1 + 2) {}     // a default that is no constant expression
    $a->b++;                      // becomes `$b$a->b;`
    isset($a['x']);               // isset($variable), after reading the key
    unset($a['x']);               // unset($variable)
    $r = &$a['x'];                // a reference to a copy
}
```

The action hoists the selection to a new statement before the enclosing
one without asking whether the selection is evaluated there, once, and
unconditionally. It should not be offered for a loop condition or the
expression a `for` re-evaluates (or should insert at each place it runs),
an `elseif` condition, the body of an unbraced `if`, an arrow function's
body, a parameter, property or `static` default, or a place that is
written to or must stay a variable (an assignment target, `++`/`--`, the
operand of `isset()`/`unset()`/`??`, a `&` reference). `$a['x'] = 1` also
inserts `$variablele = $a['x'];`, a garbled name for a statement that
replaces nothing. Phoxite's
`extract_variable_is_refused_where_it_would_change_the_code` lists these
(ported in `tests/phoxite/refactor_refusals.rs`, skipped until fixed).
Separately, the action is not offered in top-level code at all.

### B980. Inline variable rewrites reads that have to stay a variable

**Impact: Medium · Complexity: Medium**

```php
function f(int $a) {
    $x = 1;
    return isset($x) ? 1 : 0;   // becomes isset(1): a parse error
}
function g() {
    $x = 1;
    $f = function () use ($x) { return $x; };   // use (1): a parse error
}
function h() {
    $x = [1];
    sort($x);                   // sort([1]): by-reference argument
}
function i(int $a) {
    $b = $a;
    $a = 2;
    return $b;                  // return $a: now 2
}
function j(array $items) {
    $x = 1;
    extract($items);            // may overwrite $x
    return $x;                  // return 1
}
```

The action checks that the variable is assigned once and its value is
pure, but not where each read sits or what happens between the
assignment and the read. It should refuse (not offer the action) when a
read is the operand of `isset()`, `unset()` or `empty()`, a closure's
`use`, a by-reference argument or `&` target, or an array write
(`$x[] = …`); when a variable the value reads is written between the
assignment and a read; and when `extract()`, `compact()`, `$$name` or
`get_defined_vars()` can see the variable. Phoxite's
`inline_variable_is_refused_where_the_value_would_change` lists these
(ported in `tests/phoxite/refactor_refusals.rs`, skipped until fixed).

### B981. Extract function accepts selections whose behaviour it changes

**Impact: Medium · Complexity: Medium**

```php
function f($x) {
    if ($x) {          // select the if
        return 1;
    }
    return 2;
}
```

The early return becomes `if (!fGuard($x)) return 1;` with the guard
declared `fGuard(int|float|string|array|false|null $x)` and
`@param 0|0.0|''|'0'|array{}|false|null $x`: the parameter is typed with
what `$x` is *after* the selection (narrowed by the `if`), not what it
is on entry, so `f(true)` or `f(new Foo)` now throws a `TypeError`.

The action is also offered where extracting changes what runs:

- `yield $a;` moves into a function that is now a generator nobody
  iterates.
- `echo $$n;` reads a variable of the caller's scope by name, which the
  new function does not have.
- `$r = &$a;` and `global $g;` are offered but resolve to no edit at all.

Parameters of an extracted function must take the type at the start of
the selection, and selections holding `yield`, variable variables,
reference assignments, or `global`/`static` declarations should not
offer the action. Phoxite's
`extract_method_is_refused_where_control_or_variables_would_change`
lists these (ported in `tests/phoxite/refactor_refusals.rs`, skipped
until fixed).

### B990. Rename does not check whether the new name is taken

**Impact: Medium · Complexity: Medium**

```php
class Repo {
    public function find() {}
    public function load() {}   // rename find() to load: two load()s
}
function slugify() {}
function money() {}             // rename slugify to money: redeclared
function f(string $text) {
    $slug = trim($text);        // rename $slug to $text: merged with
    return $slug;               // the parameter
}
```

A rename applies even when the new name collides with a member of the
same class, one it inherits or uses from a trait, one a subclass
declares, a function or constant of the same namespace, or a variable in
scope. The result is broken or silently different PHP. Refuse such a
rename with a message naming the conflict.

### B991. Renaming an Eloquent column attribute edits one use

**Impact: Low · Complexity: Low**

`$post->published`, a property only the migration (and `$casts`)
declares, passes `prepareRename`, and `rename` changes that one use but
not the `$casts` key, the migration or the other reads. Refuse the
rename for a member that exists only through the model's magic, as for a
Drupal field.

## Miscellaneous

### B992. A Twig `for` variable is still offered after the loop

**Impact: Low · Complexity: Low**

```twig
{% for item in items %}{{ item }}{% else %}{{ it }}{% endfor %}
{{ it }}
```

`item` is offered (and hovers as "Set by a `for` loop") inside
`{% else %}` and after `{% endfor %}`. Twig's `ForNode` restores the
enclosing context when the loop ends, and the `else` branch runs only
when there was nothing to loop over, so `item` is not defined in either
place.

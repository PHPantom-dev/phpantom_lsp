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

### B1252. Large functions analyse slower than in 1.1.0

**Impact: High · Complexity: High**

Instructions executed by an optimized build (callgrind, so other load on the
machine does not matter), one file at a time and PHPStan's `src/` as a whole:

| Analysed | 1.1.0 | Now |
| --- | ---: | ---: |
| `wp-includes/ID3/module.audio-video.matroska.php` (WordPress) | 2.0 G | 7.8 G |
| `wp-admin/includes/class-pclzip.php` (WordPress) | 6.3 G | 7.8 G |
| PHPStan's `src/` | 33.0 G | 42.3 G |

- **Matroska** nests `while` and `switch` six deep. A nested loop entered
  with more than it was last entered with starts from what it settled on
  then, which leaves about 1,500 loop visits where 1.1.0 made 351. The loops
  still settle several times over because the method is walked in three
  contexts that share nothing (for what it assigns to a property, for its
  out-parameter, and for its own diagnostics), each with its own inference
  budget. Within a walk, `join_implied_narrowings` takes 13% and reading an
  unknown key of a large shape, which joins all its values anew each time
  (`index_segment`), 9%. `__LINE__` counts lines from the start of the file on
  every read, 2.5%.
- **Pclzip** spends its time inferring return types and by-reference
  parameters of methods that declare none, once per set of argument types.
- **PHPStan** has no single cause. The scope walk of the function bodies
  grew by about half, spread over many small steps. The largest that stand
  alone, as shares of the whole run: loading classes by name (10%, of which a
  third is reading the class again in `resolve_class_fully_inner`), looking
  for what binds `$this` in a closure from the top of the file
  (`find_closure_this_types`, 2.5%), and reading what a call writes to static
  properties (`forget_static_properties_after_impure_call`, 1%).

## Type comparison

No outstanding items.

## Conditional return types

No outstanding items.

## Standard-library return types

No outstanding items.

## Narrowing

No outstanding items.

## Generics

### B1254. An inherited method's own template is replaced by the class's template of the same name

**Impact: Low · Complexity: Low**

```php
/** @template T of int */
class Base {
    /**
     * @template T of Order
     * @param class-string<T> $class
     * @return T
     */
    public function make(string $class) {}
}
/** @extends Base<int> */
class Child extends Base {}

$child->make(Order::class); // reported: expects class-string<int>, and typed `mixed`
```

Calls on `Base` and `Base<int>` read the method's `T`. On a subclass, with or
without `@extends`, `apply_substitution_to_method` in
`src/inheritance/generics.rs` substitutes every name in the map, including the
ones the method declares itself. A method's own templates have to be left out
of the substitution, for the signature and for its assertions alike.

## Array types

No outstanding items.

## Enums

No outstanding items.

## Laravel

### B1253. Find references misses calls made through a contract's concrete class

**Impact: Low · Complexity: Medium**

A value typed as `Illuminate\Contracts\Cache\Repository`,
`Contracts\View\View` or `Contracts\Auth\Factory` has the members of the
framework's concrete class (`contract_concrete_mixin()`), and completion,
diagnostics and go-to-definition see them. Find references does not: on
`LockProvider::lock()` it lists `$concrete->lock()` for an
`Illuminate\Cache\Repository`, but not `$cache->lock()` for the contract.
The member scope in `references/member_scope.rs`, and the class descendants
it reads from the reference index, follow only the mixins a class declares.
A class that implements the contract must stay out of the scope, since it
does not get the concrete's members.

### B1258. A container key held in a variable is read as a class name

**Impact: Low · Complexity: Low**

```php
$key = 'redis';
app($key)->connection(); // resolves to the PHP extension's Redis class
```

`app('redis')` looks among the container's keys first, but only for a string
written in the call (`laravel_helper_call` in `src/laravel/rhs_calls.rs`,
`laravel_helper_call_class` in `src/laravel/return_types.rs`, and
`container_make_class` in
`src/type_engine/call_resolution/return_types/call_arms.rs`). A variable
holding the same literal falls through to the `class-string` branch of the
declared return type. The key should be read from the argument's
resolved literal type.

### B1262. Commands are not re-indexed when their base class changes

**Impact: Low · Complexity: Medium**

A command whose parent is the project's own class (`class Prune extends
NightlyTask`) is indexed only if that parent leads to Laravel's or Symfony's
`Command`. The answer is stored with the child's file. Adding `extends
Command` to `NightlyTask` later leaves `Artisan::call('tasks:prune')` reported
as unknown until the child is edited or the server restarts, and removing it
leaves the command known. `refresh_laravel_command_index` in
`src/laravel/backend/commands.rs` re-scans only the edited file. An edit that
changes a class's parent should also re-scan the files of the classes that
extend it.

## Blade

No outstanding items.

## Templates

### B1260. An optional variable in a Tempest component's slot is reported as undefined

**Impact: Low · Complexity: Low**

```html
<p>{{ $title ?? 'Home' }}</p>
<x-card>{{ $title ?? 'Home' }}</x-card> <!-- Undefined variable $title -->
```

Checking for a variable makes it optional in the body of a template, but not
in the content of a component tag. The lowering
(`src/tempest/preprocessor.rs`) puts that content in a closure, since a slot
does not see the page's local variables, and
`src/diagnostics/undefined_variables/mod.rs` treats it like any closure, whose
own variables no caller can pass. A slot does get the data the view was
rendered with, so the closure the lowering adds has to be told apart from one
the template wrote.

## Framework names in strings

No outstanding items.

## Name resolution

### B1259. `pure-Closure` is reported as an unknown class

**Impact: Low · Complexity: Low**

`@param pure-Closure(): string $f`, with or without a signature, reports
"Class pure-Closure not found". `pure-closure` in lowercase is recognised.
PHPStan compares these keywords without regard to case, so `Pure-Callable`
has the same problem. The keyword table is in `src/php_type/keywords.rs`.

## Code actions

No outstanding items.

## Workspace indexing

No outstanding items.

## Miscellaneous

### B1255. A variable naming a called method is missing from the symbol map

**Impact: Medium · Complexity: Low**

In `$this->$method()`, `$this->{$method}()`, `static::$method()` and their
`(...)` forms, the symbol map records no span for `$method`. Hover,
go-to-definition and find references do nothing there, and renaming the
variable from its assignment leaves the call with the old name, which breaks
the code. Property access (`$this->$name`) is right: it extracts the
selector's `Variable` and `Expression` forms.

`extract_method_call`, `extract_static_method_call` and
`extract_partial_application_expr` in
`src/symbol_map/extraction/expressions/calls.rs` only handle an `Identifier`
selector. They should share the other arms with
`src/symbol_map/extraction/expressions/member_access.rs`.

### B1256. A variable bound in a partial application is reported as unused

**Impact: Low · Complexity: Medium**

```php
$search = 'a';
return str_replace($search, ?, 'abc'); // Unused variable $search
```

The same goes for `$this->a($x, ?)` and `static::b($x, ?)`. The scope
collector's `PartialApplication` arm (`src/scope_collector/collector.rs`)
walks the callee but never the bound arguments.

Walking them as plain reads is not enough: `preg_match('/a/', ?, $matches)`
binds `$matches` by reference, so it would then be reported as undefined. The
arguments need the by-reference handling ordinary calls get, with
placeholders keeping their positions. A callee on an inferred receiver
(`$obj->fill(?, $out)`) is looked up through its call site
(`ByRefCallKind::CallAt`), and the symbol map records none for a partial
application, so that has to be added too.

### B1261. Reassigning a variable hides that its first value was unused

**Impact: Low · Complexity: Medium**

```php
try {
    run();
} catch (Exception $e) { // never read, not reported
}
$e = 'done';
echo $e;
```

The same goes for `$a = 1; $a = 2; echo $a;`. The unused variable check
(`has_reads_in_scope` and `is_caught_value_read_later` in
`src/diagnostics/unused_variables.rs`) asks whether the name is read anywhere
the value could reach, not whether another write always comes first. It has to
know which write a read sees, on every path: a write in one branch, in a loop
or in a `try` that may throw leaves the first value readable.

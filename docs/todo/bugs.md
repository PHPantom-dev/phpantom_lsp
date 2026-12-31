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

## Generics

### B1263. A subclass's template is captured by an inherited method's own template of the same name

**Impact: Low · Complexity: Medium**

```php
/** @template T */
class Base {
    /**
     * @template U of object
     * @param class-string<U> $class
     * @param T $value
     * @return array{U, T}
     */
    public function pair(string $class, $value) {}
}
/**
 * @template U
 * @extends Base<U>
 */
class Child extends Base {}

/** @param Child<int> $child */
function test(Child $child): void {
    $child->pair(Order::class, 5); // reported: argument 2 expects Order
}
```

The call should return `array{Order, int}` and gives `array{Order, Order}`.
Inheriting the method binds the parent's `T` to the child's `U`, written as
the bare name, and the signature then holds two different templates both
called `U`. Whatever binds the method's `U` binds the child's with it. The two
have to stay apart once they share a signature, by the scope that declares
them or by renaming the method's own template when the substitution would
capture it (`apply_substitution_to_method` in `src/inheritance/generics.rs`).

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

No outstanding items.

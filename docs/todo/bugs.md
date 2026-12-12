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
hooks in. Merged upstream in
[carthage-software/mago#3089](https://github.com/carthage-software/mago/pull/3089),
after 1.65.1, so it waits on the next release; bump once a release with it
is pinned. Lowering `OPERANDS` in the tests or raising
`PARSE_WORKER_STACK_SIZE` would only hide the crash.

## Type comparison

No outstanding items.

## Conditional return types

### B1091. A conditional `@phpstan-this-out` type is not decided

**Impact: Low-Medium · Complexity: Low**

```php
/** @phpstan-this-out ($key is null ? static<TKey|int, TValue> : $this) */
public function prepend($value, $key = null) {}

$items->prepend(0);
$items;   // `$key is null ? Collection<int, int> : Collection<int, int>`
```

A conditional return type is decided against the call's arguments, an
omitted one by its default; a conditional `@phpstan-this-out` is not, so
the variable takes the unresolved conditional as its type. Decide it the
way a conditional return is. Found by the ported Larastan fixtures, which
mark it with this entry's title.

## Standard-library return types

No outstanding items.

## Narrowing

No outstanding items.

## Array types

No outstanding items.

## Laravel

### B1087. A higher-order proxy binds the method name as the collection's key

**Impact: Medium · Complexity: Low**

```php
/** @property-read HigherOrderCollectionProxy<'each', TValue, static> $each */

$users->each->delete();   // Collection<'each', User>, should be Collection<int, User>
```

`EnumeratesValues` declares each higher-order property as
`HigherOrderCollectionProxy<'method', TValue, static>`, and the proxy
answers a call with its `TCollection`. The `static` in the property's
generic arguments is substituted with the proxy's own template arguments,
so the collection's key becomes the method name. `static` in a property's
type is the class the property is read on (`Collection<int, User>`), so it
should be resolved against the receiver before the proxy's templates are
bound. Marked `// SKIP: a higher-order proxy binds the method name as the
collection's key` in `tests/larastan/`.

### B1088. A relation property's collection drops its key type

**Impact: Medium · Complexity: Low**

```php
$user->accounts;   // AccountCollection<Account>, should be AccountCollection<int, Account>
$user->children;   // Collection<User>, should be Collection<int, User>
```

The property a to-many relation adds is typed with the related model's
collection and only the model as argument, so the model lands on the
collection's key template and the value is unbound. Give it the key type
too, as the relation's `get()` does. Marked `// SKIP: a relation
property's collection drops its key type`.

### B1089. A static call on a class-string variable or union is not resolved

**Impact: Medium · Complexity: Medium**

```php
/** @param class-string<Model> $modelClass */
$modelClass::find(1);         // mixed, should be Model|null

/** @param class-string<User>|class-string<Post> $userOrPostClass */
$userOrPostClass::find(1);    // stdClass|null, should be Post|User|null
```

A static call on a variable holding a `class-string<T>` should resolve
against `T`, and on a union of class-strings against each member. A
model's static calls forward to its builder through `__callStatic`, and
that forwarding is lost: a single class-string gives `mixed`, a union
lands on the query builder's `find()`. Marked `// SKIP: a static call on a
class-string variable or union is not resolved`.

### B1090. A closure a relation forwards to its builder keeps `TModel`

**Impact: Medium · Complexity: Low-Medium**

```php
$user->roles()->each(function ($role) {});         // $role: TModel, should be Role&object{pivot: Pivot}
$user->parts()->chunk(10, function ($parts) {});   // $parts: Collection<int, TModel>
```

`each()`, `chunk()`, `chunkById()` and their kin are the builder's,
reached from a relation through `@mixin Builder<TRelatedModel>`. The
return type is substituted, but the closure's parameter types are taken
from the builder's declaration unsubstituted. The ported Larastan
fixtures mark it with this entry's title.

### B1092. A call on a union or intersection of models uses one member

**Impact: Low-Medium · Complexity: Low-Medium**

```php
/** @var User|Account $union */
$union->group();           // BelongsTo<Group, User>, should be one BelongsTo per model

/** @var User&OnlyUsers $userAndAuth */
$userAndAuth->newQuery();  // Builder<User>, should be Builder<User&OnlyUsers>
```

A method whose return type depends on `$this` (`static`, a relation's
declaring model) is resolved once, against one member, instead of per
member of a union, and against the whole intersection. Marked `// SKIP: a
call on a union of models uses one member` and `// SKIP: a call on an
intersection with a model keeps only the model`.

### B1093. Array access on a paginator drops `null`

**Impact: Low · Complexity: Low**

```php
User::paginate()[0];   // User, should be User|null
```

`AbstractPaginator::offsetGet()` is declared `@return TValue|null`, and
array access on an `ArrayAccess` object should take that return type.
The `null` is dropped. The ported Larastan fixtures mark it with this
entry's title.

### B1094. `#[UseEloquentBuilder]` naming a non-builder breaks `query()`

**Impact: Low · Complexity: Low**

```php
#[UseEloquentBuilder(Model::class)]   // Laravel ignores it: not a builder
abstract class InvalidBuilderParent extends Model {}
class InvalidBuilderChild extends InvalidBuilderParent {}

InvalidBuilderChild::query();   // Model<InvalidBuilderChild>, should be Builder<InvalidBuilderChild>
```

Laravel uses the attribute's class only when it is an Eloquent builder.
PHPantom takes any class it names (`extract_customisation` in
`src/virtual_members/laravel/model_extraction/attributes.rs`); the check
belongs where the custom builder is resolved, since extraction does not
load classes.

## Blade

### B1095. A multi-file Livewire component's view does not read its class

**Impact: Low-Medium (Livewire 4 projects) · Complexity: Medium**

```
resources/views/components/⚡counter/counter.php
resources/views/components/⚡counter/counter.blade.php
```

A Livewire 4 multi-file component writes its class as `new class extends
Component { … };` in `name.php` beside its view `name.blade.php`, and
Livewire renders the view with that class bound to `$this` and its public
properties as variables, as it does for a single-file component. The PHP
file is parsed as an ordinary file, so the class is anonymous and only
reachable from inside the file: the view's `$this` is untyped, its
properties are reported undefined, its `wire:` values are not checked or
completed, and a `<livewire:counter>` tag offers no attributes. The class
needs a project-wide name, derived from its path the way a single-file
component's is (`view_component_class_name` in `src/blade/mod.rs`), so the
view can be wrapped in a method of it (`template_component_scope` in
`src/blade/backing_class.rs`) and `livewire_target_class` in
`src/blade/discovery.rs` can resolve a `LivewireTarget::File` naming the
PHP file. Naming the anonymous class where the parser extracts it
(`src/parser/anonymous.rs`) breaks the `__anonymous@` lookups that find
`$this` inside it, so the name has to be given without losing those.

## Templates

No outstanding items.

## Framework names in strings

No outstanding items.

## Name resolution

No outstanding items.

## Code actions

No outstanding items.

## Miscellaneous

### B1097. A Mockery mock loses the mocked class from Mockery 1.6.13 on

**Impact: Medium-High · Complexity: Medium**

```php
$repo = Mockery::mock(OrderRepository::class);
$repo->shouldReceive('findOpne');   // not reported
new OrderService($repo);            // expects OrderRepository, got Mockery\MockInterface
```

`Mockery::mock()`, `spy()` and `namedMock()`, and the `mock()` helpers,
keep the mocked class only through the `@template TMock` docblock Mockery
1.5 to 1.6.12 declared on them. Mockery 1.6.13 dropped it and returns plain
`MockInterface`, so on the current release a mock is not the class it
mocks: passing it where the class is expected is a type mismatch, its
methods are unknown, and the method an expectation names is checked
against nothing. PHPStan's Mockery extension decides the type from the
arguments instead (`MockDynamicReturnTypeExtension`): every `::class` or
class-name string before the first array or closure, a string that lists
several (`Foo::class . ', ' . Bar::class`), with an `alias:` or `overload:`
prefix or a `[method]` suffix removed, and for `namedMock()` all but the
first. Decide it the same way for every Mockery version, which also covers
the spellings the template never did. The ported Mockery fixtures in
`tests/fixtures/phpstan_phpunit/` (`mockery`, `mockery_bar`,
`mockery_different_namespace`, `mockery_isolated`) mark every report this
causes as a false positive.

### B1098. `@covers` naming a namespaced function is read as a class

**Impact: Low · Complexity: Low**

```php
/** @covers \App\formatPrice */
final class FormatPriceTest extends TestCase {}
```

Up to PHPUnit 9, `@covers` without `::` names a function as well as a
class, and PHPUnit tries both. PHPantom emits the name as a class
reference only, so it reports `Class App\formatPrice not found` and does
not navigate to the function. The ported `class_covers_exists` fixture
marks it as a false positive.

### B1099. A `setUp()` that always ends the test is told to call the parent's

**Impact: Low · Complexity: Low-Medium**

```php
protected function setUp(): void
{
    $this->markTestSkipped('Needs a database');
}
```

A hook whose every path ends the test, through `markTestSkipped()`,
`markTestIncomplete()`, `fail()` or a `throw`, never lets the parent's
hook matter, and PHPStan does not report it. `missing_parent_calls()`
(`src/diagnostics/parent_calls.rs`) does. Skip a body whose end
`body_end_is_reachable()` finds unreachable with typed flow facts, as
`missing_return.rs` builds them, and that holds no `return`. The ported
`should_call_parent_methods` fixture marks the six cases as false
positives.

### B1096. An `analyze` path that holds a PSR-4 root is cut down to that root

**Impact: Medium · Complexity: Low**

```json
{ "autoload-dev": { "psr-4": { "Acme\\Testing\\": "public/lib/testing/classes/" } } }
```

`phpantom_lsp analyze public` should check every file under `public/`.
`discover_user_files` (`src/analyse/run.rs`) sorts each directory filter
by whether it overlaps a PSR-4 root in either direction, and an
overlapping filter only crops the walk of the PSR-4 roots. A filter that
contains a root is therefore walked as just that root, and the rest of it
is skipped without a word. On Moodle, `analyze public admin lib` reports on
33 files instead of the 13,886 a full walk finds diagnostics in. Only a filter inside a root should crop
that root's walk; one that contains a root should be walked whole, still
skipping `vendor/`.

### B1100. An unknown property on an object shape names the internal `__object_shape` class

**Impact: Low · Complexity: Low**

```php
/** @param object{id: string, email: string|null} $u */
function f(object $u): void {
    echo $u->emial;   // Property __object_shape::$emial not found
}
```

An object shape resolves to a synthetic `__object_shape` class
(`src/types/resolved_type.rs`), and the unknown-member diagnostic prints
that class name as the owner. The user never wrote it and cannot look it
up. Name the shape as written, the way PHPStan does
(`object{id: string, email: string|null}::$emial`).

### B1101. Inside the file that declares a class, an override stub laid over it is half read

**Impact: Low · Complexity: Medium**

```php
namespace Illuminate\Database {
    class Connection {
        /** @return mixed */
        public function selectOne($query) {}
    }
}
namespace App {
    function run(\Illuminate\Database\Connection $db): void {
        $row = $db->selectOne('select 1');   // stdClass, expected stdClass|null
    }
}
```

An override stub, PHPantom's own under `overrides/` or a `[stubs]` path's
class, is laid over a class when `find_or_load_class` loads it
(`src/resolution/class_overrides.rs`). A call written in the file that
declares the class also reads that file's own parse of it, which has no
override, and the two answers mix: here the overlay's `stdClass|null`
loses its `null`. With the class in its own file, as vendor code is, the
call resolves to `stdClass|null`. Find the path that reads the file's own
class for a call's return type and have it take the loaded class.

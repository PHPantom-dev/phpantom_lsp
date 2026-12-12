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

### B1105. A class that implements a `class_alias()` name is not a subtype of the aliased class

**Impact: Medium · Complexity: Low-Medium**

```php
namespace core\output;
interface renderable {}
class_alias(renderable::class, \renderable::class);
class renderer_base { public function render(renderable $widget) {} }

// elsewhere
class widget implements \renderable {}
$renderer->render(new widget());   // expects core\output\renderable, got widget
```

The alias name reads as the class it aliases wherever it is written as a
type, but a class that lists the alias in `implements` or `extends` is not
accepted where the aliased class is expected. Moodle's output classes
implement the legacy `\renderable` and `\templatable` names, so every
`render()` of one is reported (about 275 times across Moodle's code).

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

### B1111. A loose or non-string comparison of `$x ?? <fallback>` does not narrow `$x`

**Impact: Low · Complexity: Low**

```php
function foo(?string $x) {
    if (($x ?? '') == '') { return null; }
    $x;   // string|null, should be non-empty-string
}
function bar(?int $i) {
    if (($i ?? 0) > 0) { $i; }   // int|null, should be int<1, max>
}
```

A strict `===` or `!==` between `$x ?? ''` and a string rules out the
fallback and so `null`, but the same comparison written with `==`, `!=`, a
relational operator, or against an `int`, `bool` or object fallback (or an
offset or nullsafe read on the left) leaves `$x` as it was. Apply the
narrowing for every comparison whose outcome the fallback cannot satisfy.
PHPStan's `bug-15748.php` (`tests/PHPStan/Analyser/nsrt/`) is the spec and
ports once this is fixed.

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

### B1104. `array_flip(self::CONST)` in an anonymous class loses the constant's type

**Impact: Low-Medium · Complexity: Low-Medium**

```php
return new class extends Migration {
    /** @var array<string, string> */
    private const array PREFIXES = ['App\A\\' => 'App\B\\'];

    public function down(): void
    {
        self::PREFIXES;              // array{'App\\A\\\\': 'App\B\\'}
        array_flip(self::PREFIXES);  // array<int|string, int|string>
    }
};
```

In a named class the same call gives `array<'App\B\\', 'App\\A\\\\'>`,
and `self::PREFIXES` on its own resolves in both. So the path that reads
a call's arguments to work out its return type resolves `self` some other
way, one that cannot find an anonymous class, and falls back to the
function's declared signature. Passing the result to an
`array<string, string>` parameter is then reported as a type mismatch.
Laravel migrations, which are anonymous classes, are where this shows up.
Find where the argument-dependent return types resolve `self` and route it
through the enclosing class the forward walker already knows.

### B1106. A file nothing has fully parsed is read without its namespace and imports

**Impact: Low-Medium · Complexity: Medium**

```php
// main.php
require_once __DIR__ . '/boot.php';
echo $thing;                  // Thing, expected Other\Thing

// boot.php, not open and not yet indexed
namespace Lib;
use Other\Thing;
$thing = new Thing();
```

Reading another file's code to type something here (the variables an
include leaves in `includes.rs`, what a file assigns a global in
`global_assignments.rs`) builds its loaders from `Backend::file_context`.
The namespace and imports in that context come from the file's
`FileState`, which only `update_ast` stores: a lazy
`parse_and_cache_file` publishes the file's classes but no state, so the
names in its code resolve as global ones. Once the workspace index has
parsed the file the answer is right, so this shows up before indexing
finishes and for library files outside it. `update_ast` cannot simply be
called there, since a file the class loader already parsed takes its
re-parse branch and evicts the resolved classes that depend on it in the
middle of a pass. Have the lazy parse keep the state `file_context` reads,
or build it from the content for these readers.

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

### B1107. Looking up a built-in constant re-declares its stub file's classes

**Impact: Medium · Complexity: Medium**

```php
json_encode($model, JSON_THROW_ON_ERROR);
```

The first lookup of a built-in constant parses the stub file that declares
it with `update_ast`, the editor's path, under a
`phpantom-stub://const/<NAME>` URI (`lookup_constant_candidates` in
`src/resolution/constants.rs`). Every class that file declares is published
again under that URI, and when a class lookup already loaded the same file
under its `phpantom-stub://<Class>` URI, publishing reports the
classes as changed: `apply_ast_index_updates_batch` evicts every resolved
class that depends on them and resolves them again on the spot. For
`JSON_THROW_ON_ERROR`, `json.php` declares `JsonSerializable`, which every
Eloquent model implements, and the lookup takes 400 ms in `analyze` on a
6,000-file Laravel project, every run, against 0.07 s for parsing every
other stub that run needs. In the editor, it also marks every open file's
diagnostics stale. The constant path also has no claim on
`parse_inflight`, so two threads that miss the same constant both parse
its file (`PHP_INT_MAX` and `FILTER_VALIDATE_BOOLEAN` were parsed twice in
that run). Load a constant's stub through the same claimed, cached parse
as a class or function from that file, so a stub file is published once
under one URI.

### B1108. Class constants are offered through `@mixin`

**Impact: Low · Complexity: Low**

```php
/** @mixin ShoppingCart */
class CurrentCart {}

CurrentCart::MAX_ITEMS;   // completes, but PHP has no way to reach it
```

A `@mixin` stands for members forwarded at runtime by `__call`,
`__callStatic` and `__get`, and none of those can forward a class
constant, so PHPStan merges only a mixin's methods and properties. PHPantom
merges its constants too: completion offers them after `::`, and hover and
definition follow them. `test_completion_mixin_constants_available_via_double_colon`
in `tests/integration/completion_mixins.rs` asserts the wrong behaviour and
flips with the fix.

### B1109. With two traits, one's abstract method hides the other's concrete one

**Impact: Low-Medium · Complexity: Low**

```php
trait NeedsName { abstract public function name(): string; }
trait HasName { public function name(): string { return 'x'; } }

class User { use NeedsName, HasName; }
(new User)->name();   // resolved to the abstract declaration
```

When two used traits declare the same method and one is abstract, PHP takes
the concrete one whatever the order of the `use` list. Trait merging
(`src/inheritance/traits.rs`) keeps whichever method it inserts first, so
`use NeedsName, HasName` resolves to the abstract method: hover shows its
docblock, definition goes to it, and a body-inferred return type is lost.
Let a concrete trait method replace an abstract one already merged; an
explicit `insteadof` still decides on its own.

### B1110. A timed-out or cancelled external tool leaves its child processes running

**Impact: Medium · Complexity: Low-Medium**

`run_command_with_timeout` in `src/process.rs` stops an external tool
(PHPStan, PHPCS, PHPMD, Mago, a formatter) that runs past its timeout or
is cancelled with `child.kill()`, which ends only the process PHPantom
started. Anything that process started survives it: the PHP process behind
a shell-script wrapper, or the workers of PHPStan's parallel analysis. They
keep using CPU and memory after the editor has given up on the result. Start each tool in its
own process group (`process_group(0)` on Unix) and kill the group
(`killpg`); on Windows, put the child in a job object that kills its
members when closed.

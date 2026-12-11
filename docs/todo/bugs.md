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

No outstanding items.

### B1086. A view-based Livewire component's own class is not read

**Impact: Medium (Livewire 4 and Volt projects) · Complexity: Medium**

```blade
<?php
use Livewire\Component;

new class extends Component {
    public array $todos = [];

    public function add(): void { $this->todos[] = ''; }
};
?>

<button wire:click="add">Add</button>
@foreach ($todos as $todo) {{ $todo }} @endforeach
```

A Livewire 4 single-file component, or a Volt one, carries its class in
the template's `<?php` block, and Livewire renders the rest of the
template with that class bound to `$this` and its public properties as
variables. The preprocessor lowers the block inside the template's
wrapper function like any other PHP, so the `use` lands in a function
body, `$this` inside the class's own methods does not resolve
(`unresolved_member_access`), and the template's `$todos` is reported
undefined. The block should be emitted at the top level, with the class
named, and the template body wrapped in a method of it the way a
class-based component's view is (`this_class`). A multi-file component
(`name.php` beside `name.blade.php`) needs the same, with the class read
from the PHP file. Once the class is known, the `wire:` values in the
template, and the attributes of a `<livewire:…>` tag naming the
component, can be checked and completed against it as they are for a
class-based component (`livewire_view_component` in
`src/blade/wire_attributes.rs`).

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

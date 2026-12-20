# PHPantom — Laravel

Known gaps and missing features in PHPantom's Laravel Eloquent support.
For the general architecture and virtual member provider design, see
`ARCHITECTURE.md`.

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## Out of scope (and why)

| Item | Reason |
|------|--------|
| Container bindings registered dynamically or conditionally | Binding names or targets computed at runtime (variables, environment switches, loops) cannot be recovered statically. Literal `bind('name', Target::class)`-style registrations in app and package service providers are recovered, as are the `$bindings` / `$singletons` arrays. Names in the framework's own `registerCoreContainerAliases()` and the app's alias config already resolve via parsing. |
| Facade `getFacadeAccessor()` with string aliases | Requires booting the application. `@method static` tags provide a workable fallback. |
| Blade templates | Separate project. See `blade.md` for the implementation plan. |
| Model column types from a live database connection | Requires a reachable, migrated database plus credentials, and answers "true for that database" rather than "true for this code". Committed schema artifacts (migration files, `database/schema/*.sql` dumps) are now parsed statically (schema dump + migration scanning). |
| Legacy Laravel versions | We target the generic annotation style current Laravel and the PHPStan Laravel extensions use. Older code may degrade gracefully. |
| Application provider scanning | Low-value, high-complexity. |
| Macro discovery (`Macroable` trait) | Requires booting the application to inspect runtime `$macros` static property. `@method` tags provide a workable fallback. |
| Facade → concrete resolution via booting | Requires booting (`getFacadeRoot()`). When `getFacadeAccessor()` returns a `::class` reference, static resolution is possible without booting. See "Facade completion" section below. |
| Contract → concrete resolution | Fully out of scope, including core framework contracts. Calling a concrete-only method on a contract-typed value is unsound per the declared types — the diagnostic is intended, exactly as `fn (A $a) => $a->bMethod()` is not a false positive just because `B extends A` at every call site. Where the *framework's own* docblock is needlessly wide, fix the docblock upstream or via stub patches. |
| Manager → driver resolution | Requires instantiating the manager at runtime. |
| Narrowing a `MorphTo` relation to concrete models | `$comment->commentable` resolves to the generic `Illuminate\Database\Eloquent\Model`, which is what the relation declares. The morph map is global rather than per-relation, so the only type it could supply is a union of *every* mapped model — a sound upper bound that is far wider than the truth and would report a concrete method as "not found on any of the N possible types". Annotate the relation with `@return MorphTo<Post\|Video, $this>` where the target set is actually known. |

---

## Philosophy (unchanged)

- **No application booting.** We never boot a Laravel application to
  resolve types.
- **Declared types are the contract.** A diagnostic is a false
  positive only if the code is correct *per the declared types* of
  what it calls. Code that works because of runtime container state
  (contract-typed values whose binding happens to be a specific
  concrete, string aliases from arbitrary providers) is flagged
  intentionally; the remedy is an assert, a narrower type in the
  code, or an upstream docblock fix — never a resolver assumption
  baked into PHPantom. When we do read framework/project facts, we
  *parse* the installed source and bail gracefully if the shape is
  unrecognized; we never ship version-specific baked-in lists.
- **Code-declared types win.** Column types declared in code (casts,
  accessors, `@property` tags, attribute defaults) are the most accurate
  source and always take precedence. Committed schema artifacts
  (migration files, `database/schema/*.sql` dumps) are now parsed
  statically via schema dump and migration scanning. A live database
  connection remains out of scope.
- **Generic relationship hints preferred.** We expect relationship methods
  to carry the generic `@return HasMany<Post, $this>` annotation that the
  PHPStan Laravel extensions read. Fallback heuristics are best-effort.
- **Facades rely on `@method` tags.** Laravel's facades ship with
  comprehensive `@method static` tags (2,047 across all facades as of
  Laravel 12.x) generated by a script. Our PHPDoc provider already
  parses these, and where a tag is too wide because the generator
  flattened it, a static call falls through to the class the facade's
  `getFacadeAccessor()` names. The residual gap is upstream: the
  generator throws away template parameters, generic arguments and
  conditional returns that the source method declares. See L1.

---

## L1. Facade completion — upstream `@method` generator improvement

Facades are the primary way Laravel developers interact with framework
services (`Cache::get(...)`, `DB::table(...)`, `Route::get(...)`, etc.).
The facade pattern works by forwarding static calls on the facade class
to instance methods on a concrete service class via `__callStatic()`.

Every facade already ships with comprehensive `@method static` tags
(2,047 tags across all facades in Laravel 12.x), generated by
Laravel's `facade-documenter` script.

### The problem: flattened signatures

The generator throws away everything the source method's docblock says
beyond a bare type name. The `Application` class has:

```php
/**
 * @template T of object
 * @param class-string<T> $abstract
 * @return T
 */
public function make($abstract) { ... }
```

But the `App` facade emits:

```php
@method static object|mixed make(string $abstract, array $parameters = [])
```

Four separate losses, all in `facade.php`:

- Template parameters (`T of object`) are resolved to their bound or to
  `mixed`.
- Generic arguments are dropped (`Collection<int, User>` →
  `Collection`).
- Conditional returns are unioned
  (`($id is int ? static : Collection)` → `static|Collection`).
- `class-string<T>` collapses to `string`, losing the binding that
  connects the argument to the return.

Every consumer of the tags — us, PHPStan, Psalm, PhpStorm — is left
with a signature far wider than the truth.

### Why this has to be fixed upstream

Resolving facades ourselves by parsing `getFacadeAccessor()` covers
only part of the problem:

1. **Half the facades use string aliases.** `Auth` returns `'auth'`,
   `Cache` returns `'cache'`, `DB` returns `'db'`. We resolve the ones
   the framework's own `registerCoreContainerAliases()` and the app's
   config declare; a binding registered at runtime by an arbitrary
   provider stays unresolvable without booting.
2. **The `@see` annotations are informal.** Facades list multiple
   `@see` classes (e.g. `Auth` references both `AuthManager` and
   `SessionGuard`), and the relationship between them isn't formal
   (one may be a `@mixin` of the other). We'd be reverse-engineering
   an undocumented script's output logic.
3. **Only PHPantom would benefit.** Any resolution technique we build
   is specific to our tool. Other IDEs and LSPs face the same problem.
4. **Manager pattern complicates things.** Many facades delegate to a
   "manager" class (`AuthManager`, `CacheManager`) which in turn
   delegates to a "driver" (`SessionGuard`, `FileStore`). The
   `@method` tags are already a flattened merge of both levels. We'd
   need to replicate that merging logic.

### Upstream generator changes

**PR target:** `laravel/facade-documenter`
(https://github.com/laravel/facade-documenter). The entire generator
is a single file (`facade.php`, ~850 lines) that uses PHPStan's own
phpDoc parser. The functions that flatten:

- `resolveDocblockTypes()` — the `GenericTypeNode` branch strips
  generic arguments entirely. Needs to preserve args in the output
  string.
- `handleUnknownIdentifierType()` — when encountering a template
  parameter like `T`, resolves it to its bound (`T of object` →
  `object`) or `mixed`. Needs to instead emit `T` as-is and add a
  `<T of object>` clause after the method name in the `@method` tag.
- `ConditionalTypeForParameterNode` handling — unions the if/else
  branches. Needs to preserve the conditional syntax verbatim.
- The `class-string` case in `IdentifierTypeNode` handling — maps
  `class-string` to `string`. Needs to preserve `class-string<T>`.

### Tooling support for the richer syntax

Laravel will not emit tags that break the tools their users run, so
the four changes have very different odds. Support as researched:

| Change | PHPStan | Psalm | PhpStorm | Intelephense | PHPantom |
|---|---|---|---|---|---|
| Generic args (`Collection<int, User>`) | yes | yes | yes, since 2022.1 ([WI-62267](https://youtrack.jetbrains.com/issue/WI-62267), Verified) | unknown | yes |
| Conditional return (`($id is int ? A : B)`) | yes | yes | unknown | yes, since 1.15.0 | yes |
| `class-string<T>` preserved | yes | yes | needs the template below | unknown | yes |
| Inline `<T of object>` after the method name | yes | **no** | **no** | unknown | yes |

The last row is the blocker. PhpStorm reports a false-positive
`Undefined class 'T'` inspection for a template referenced from a
`@method` tag ([WI-64921](https://youtrack.jetbrains.com/issue/WI-64921),
Open since 2022; the inference half is
[WI-72659](https://youtrack.jetbrains.com/issue/WI-72659), In Progress).
Psalm parses each `@method` entry with its own `ParseTreeCreator` and
raises `InvalidDocblock` when the entry does not come out as a method
tree; its method-name regex requires the name to be followed directly
by `(`, so `make<T of object>(` is not recognised as a method at all
(`Internal/PhpVisitor/Reflector/ClassLikeDocblockParser.php`). Neither
degrades gracefully.

So split the upstream work:

1. **Generic arguments, conditional returns, `class-string` without a
   template arg.** No known breakage anywhere, immediate benefit in
   four tools. Submit these first, as separate PRs so one contentious
   change cannot stall the rest.
2. **Inline templates.** Hold until PhpStorm ships WI-64921/WI-72659,
   or propose it as a `@phpstan-method` line that coexists with the
   plain `@method` so tools that choke keep reading the flattened one.

**Impact: High · Complexity: High (upstream PRs)**

---

## L77. Real-time facades

**Impact: Medium · Complexity: Medium**

```php
use Facades\App\Services\Pricing;

Pricing::total($cart);   // Class Facades\App\Services\Pricing not found
```

Prefixing any class name with `Facades\` makes Laravel's `AliasLoader`
generate a facade for it on first use: a class extending
`Illuminate\Support\Facades\Facade` whose accessor is the class after
the prefix, so every public method of `App\Services\Pricing` can be
called statically. PHPantom reports the name as an unknown class and
resolves none of the calls. laravel-ide-helper covers this by writing a
stand-in class into `_ide_helper.php`, which PHPantom skips, so a
project that drops ide-helper (as the startup notice suggests) loses
it with nothing in its place.

Resolve a name under `Facades\` that no file declares, and whose
remainder is a class PHPantom knows, to a synthesized facade class
with that accessor. The existing facade forwarding then supplies the
static calls, with completion, hover and go-to-definition landing on
the target class.

---

## Model property source gaps

The `LaravelModelProvider` synthesizes virtual properties from several
sources on Eloquent models. The table below summarises what we handle
today and what is still missing.

### What we cover

| Source | Type info | Notes |
|--------|-----------|-------|
| `$casts` / `casts()` | Rich (built-in map, framework `As*` class casts with `of()` / `using()` generics, custom cast `get()` return type, enum, `Castable`, `CastsAttributes<TGet>` generics fallback) | |
| `$attributes` defaults | Literal type inference (string, bool, int, float, null, array) | Fallback when no `$casts` entry |
| `$fillable`, `$guarded`, `$hidden`, `$visible` | `mixed` | Last-resort column name fallback |
| Legacy accessors (`getXAttribute()`) | Method's return type | |
| Modern accessors (returns `Attribute`) | First generic arg of `Attribute<TGet>`, or `mixed` when unparameterised | |
| Relationship methods | Generic params or body inference | |
| Relationship `*_count` properties | `int` | `{snake_name}_count` for each relationship method |

### Gaps (ranked by impact ÷ effort)

---

#### L45. `*_count` properties are offered on every relationship

**Impact: Low-Medium · Complexity: High**

For each relationship method we synthesize a `{snake_name}_count`
property typed `int`, unconditionally. At runtime the attribute only
exists when the query that produced the model called `withCount()` /
`loadCount()`, or when the model lists the relation in `$withCount`.
So `$post->comments_count` completes and hovers cleanly even where it
is guaranteed to be `null`, and a user reading the completion list
cannot tell which of the two `comments`-derived entries is real.

The trade-off is deliberate: `withCount()` is common enough that
dropping the properties entirely would cost more than it gains, and
the alternative needs call-site tracking we do not have. Doing this
properly means threading "which counts were eager-loaded" from the
builder chain (`Post::withCount('comments')->first()`) into the model
type, which is the same machinery L8 needs for `withSum()` and
friends. `$withCount` on the model is the easy half and could be read
declaratively like `$casts` is today.

Until then the properties stay, so this is a precision gap rather
than a missing feature. Reported as a follow-up on
[#312](https://github.com/PHPantom-dev/phpantom_lsp/issues/312).

#### L8. `withSum()` / `withAvg()` / `withMin()` / `withMax()` aggregate properties

**Impact: Low-Medium · Complexity: High**

Less common than `withCount`; only affects codebases using aggregate
eager-loading. Cannot be inferred declaratively from the model alone;
requires tracking call-site string arguments.

Similar to `withCount`, these aggregate methods produce virtual
properties named `{relation}_{function}_{column}` (e.g.
`Order::withSum('items', 'price')` → `$order->items_sum_price`). The same
call-site tracking challenge applies, and the type depends on the
aggregate function (`withSum`/`withAvg` → `float`,
`withMin`/`withMax` → `mixed`).

The `@property` workaround applies here too.

#### L10. `RedirectResponse::withX()` dynamic methods

**Impact: Low · Complexity: Medium**

Most code uses `->with('key', $value)` instead of the dynamic
`->withKey($value)` form. Explicitly declared methods (`withErrors`,
`withInput`, etc.) already work, and `view('home')->withUser($user)`
already resolves to `View` because `View::__call` is documented
`@return \Illuminate\View\View`.

`Illuminate\Http\RedirectResponse` supports the same dynamic `with*()`
calls via `__call()`, but its `__call` is documented `@return mixed`,
so `redirect('/')->withFoo($x)` raises no diagnostic and loses the
chain:

```php
redirect('/')->withFoo($x)->withErrors($errors);   // withFoo() returns mixed
```

Larastan handles this in
`RedirectResponseMethodsClassReflectionExtension`, which treats any
`with*` call as valid and returning `$this`.

**Where to change:** a stub patch on `RedirectResponse::__call`
that returns `static` when the method name starts with `with`, or a
small virtual member provider for the one class.

A `Mailable` answers `withX()` the same way (its `__call` returns
`$this`), and a `withX()` on the `View` contract should stay the
contract rather than become the concrete `View`. The ported Larastan
fixtures mark these with the reason "dynamic `withX()` calls on views
and mailables are not typed".

#### L91. Migration column helpers and spellings the reader misses

**Impact: Low-Medium · Complexity: Low**

```php
Schema::create('posts', fn (Blueprint $table) => $table->id());   // table left incomplete
Schema::create(self::TABLE, function (Blueprint $table) {         // every table left uncertain
    $table->foreignUuidFor(User::class);                          // no column
    $table->datetimes();                                          // no created_at / updated_at
    $table->string(self::SLUG);                                   // no column
});
```

The migration reader (`virtual_members/laravel/database_schema/migrations.rs`)
leaves a table incomplete, so its model falls back to `mixed` columns,
for each of these:

- `foreignUuidFor()` and `foreignUlidFor()` are not in
  `migration_database_type()`, which knows `foreignUuid` and `foreignUlid`.
  Their column name comes from the related model's key, like
  `foreignIdFor()`'s (the `foreignIdFor()` bullet in L75); read all three
  together.
- `datetimes()` (nullable `created_at` and `updated_at`, `DATETIME`) has no
  case next to `timestamps()` in `apply_blueprint_statement()`.
- `apply_schema_call()` only walks a `Closure` second argument, so an
  arrow function `Schema::create('t', fn (Blueprint $t) => …)` marks the
  table incomplete. Its body is the one expression to walk.
- A table name is read by `table_name_value()`, which takes a literal or a
  literal `foreach` binding. A class constant there leaves the whole index
  uncertain. Column names go through `string_args()`, which scans the
  argument text for quoted strings, so `$table->string(self::SLUG)` adds no
  column. `const_eval::const_string()` with a `ClassContext` already folds
  the scanned class's own literal constants (`self::X`, `static::X`) for
  provider binding keys; feed migration arguments through it, and look up
  another class's constant (`Post::TABLE`) by its resolved FQN.

Larastan fixed the same gaps in `eca04bfd` (`foreignUuidFor()`,
`foreignUlidFor()`), `3b2e33e8` (`datetimes()`), `1aea951f` (arrow
functions), `84bb905e` and `8f878f21` (constants as column and table
names).

---

#### L92. A cast that only casts writes changes the type reads get

**Impact: Low-Medium · Complexity: Low**

```php
class Hash implements CastsInboundAttributes
{
    public function set($model, string $key, $value, array $attributes): string { /* … */ }
}

protected function casts(): array { return ['password' => Hash::class]; }

$user->password;   // the column's type, `string`
```

A caster implementing `CastsInboundAttributes` has no `get()`: Laravel
returns the stored value on a read. `resolve_cast_type()` in
`src/laravel/virtual_members/casts.rs` reads `CastsAttributes` and
`Castable` only, so such a caster falls through to `mixed`. Keep the
column's type for an inbound cast, and for a `Foo::class` cast naming a
class that does not resolve. Tusk PHP does both (e32f545,
`internal/models/eloquent_casts_test.go`).

---

## Laravel string-context intelligence (completion, hover, diagnostics)

This is the set of features that live *inside string literals* passed to
Laravel helpers and facades: `route('...')`, `config('...')`, `env('...')`,
`__('...')`, `view('...')`, and so on. The official Laravel VS Code
extension (https://github.com/laravel/vs-code-extension) is built almost
entirely around this layer, and PhpStorm + Laravel Idea cover it too.

### Why we do this statically (and they boot the app)

The PHPStan Laravel extensions gather these facts by **booting the user's
application** in the background and introspecting the live container
(`app('router')->getRoutes()`, `config()->all()`, `app()->getBindings()`,
etc.). The Laravel LSP does the same through `php artisan tinker
--execute`: 14 of its 18 data providers (routes, configs, translations,
views, models, middleware, auth, bindings, Blade components, paths, …)
run injected PHP inside the booted app; only env vars, public assets,
the Mix manifest, and controller names (regex-scraped) are gathered
statically. Its Eloquent column completion even shells out to
`artisan model:show --json` per model, which requires a **reachable,
migrated database**. PhpStorm's Laravel Idea and
`barryvdh/laravel-ide-helper` do the same thing differently: they
generate a snapshot (JSON payload or PHP stubs) that the IDE then reads.

All three share two problems:

1. **A snapshot is one environment on one code path.** The booted values
   reflect whatever bindings, config, and routes are registered under the
   default boot. A controller that rebinds a service, a config value that
   differs in production, or a route registered behind a feature flag is
   either invisible or actively wrong. The answer is "true for that boot,"
   not "true here."
2. **Staleness.** A snapshot is only as fresh as its last regeneration
   (manual for ide-helper, periodic background re-boot for the extension).
   Static scanning with a file watcher updates the instant the source file
   changes, not at the next heartbeat.
3. **Silent total failure.** When the app cannot boot (broken provider,
   missing `.env`, no database), the Laravel LSP's tinker call exits
   nonzero and every boot-dependent feature silently returns empty:
   completions, hovers, and diagnostics all vanish with no indication
   why. A static scanner keeps working on a project that doesn't boot —
   which is exactly when the developer needs tooling most.

Our position (consistent with the **No application booting** philosophy
above): the overwhelming majority of these facts live in static files we
can parse and keep fresh for free — `routes/*.php` (`->name()`),
`config/*.php` return arrays, `lang/**` PHP + JSON, `.env`, and
`resources/views/**`. We recover ~90% of the value with no code execution,
no stale snapshot, and correct behaviour on a project that doesn't even
boot. The dynamic tail (routes/config/bindings registered at runtime by a
closure) is the only part a snapshot wins on, and that is exactly the code
that is hard to reason about anyway.

### What already works

Go-to-definition is implemented for **route names** (`route()`), **config
keys**, **env vars**, **translation keys**, and **view names** via the
declaration scanners in `virtual_members/laravel/{route_names, config_keys,
trans_keys, view_names}.rs` and `dotenv.rs`. These walk the relevant source files
and resolve a string key to its declaration site. **Asset paths** (`asset()`,
`mix()`, `@vite`) and **Inertia pages** resolve against the filesystem at
request time (`virtual_members/laravel/assets.rs`). `StringKey` also
flows through find-references (rename, highlight, and semantic tokens
are L31). **Eloquent
relation and column name strings** have completion (`completion/eloquent_string.rs`).

The scanners already enumerate every valid key for go-to-definition. The
items below mostly wire that existing enumeration into three more LSP
endpoints rather than building new analysis.

#### L60. Read relation callback overrides and fallbacks from the declared signature

**Impact: Low · Complexity: Low-Medium**

Relation-callback inference steps aside when the application redeclares
a relation-query method, and falls back to a fixed type when it cannot
resolve the relation. Both decisions ignore what the declaration says:

- **Restated `@method` tags.** Any `@method whereHas(...)` or
  `@method with(...)` on a model or builder (`declared_relation_method`
  in `type_engine/variable/forward_walk/relation_callbacks.rs`) counts as
  an application override and turns inference off for that class, even
  when the tag only restates the framework signature (a common pattern
  in hand-maintained IDE docblocks). Treat a declaration as an override
  only when its callback parameter type differs from the framework's.
- **Hard-coded eager fallback.** An eager-array callback whose relation
  path cannot be resolved gets `Relation<mixed, mixed, mixed>` built in
  code rather than the element type of the declared `$relations`
  parameter. It matches Laravel's current declaration but will drift if
  the stub changes; read the declared type instead, as the other
  relation callbacks do.

#### L31. String-key rename, highlight, and semantic tokens

**Impact: Low-Medium · Complexity: Medium**

References and go-to-definition already work for indexed Laravel
string kinds, but the rename, document-highlight, and semantic-token
arms are explicit no-ops. Wiring them up exceeds the Laravel LSP (which
has none of the three): renaming a translation key updates the lang
files across every locale plus all usages; renaming a route name
updates the `->name()` declaration and all usages; highlight and
semantic tokens reuse the existing spans. Renaming a view name implies
moving the Blade file — defer that one until the rest is in place.
Symfony service IDs and container parameters are string-key spans too,
declarations included, so their rename comes with the same work.

#### L39. Unused view and translation key detection

**Impact: Low · Complexity: Medium**

The reverse of the invalid-key diagnostics: keys that are *declared*
but never referenced. The references machinery already finds all
usages of a view name or translation key; inverting it over the
declaration sets yields unused views (no
`view()`/`@include`/`@extends`/mailable reference anywhere) and unused
translation keys. Surface as an opt-in workspace report
(CLI `analyze` flag and/or code lens on the declaration), not as
always-on diagnostics — dynamic construction (`view("emails.$type")`)
makes "unused" inherently a heuristic, so it must read as "no static
reference found," never as an error.

Larastan's `UnusedViewsRuleTest` is ported as
`tests/fixtures/larastan/unused_views.fixture`, marked "a view nothing
renders is not reported".

---

#### L70. Artisan command options and arguments in calls

**Impact: Medium · Complexity: Medium**

A command's name is completed, checked and navigated in
`Artisan::call()`, but what follows it is not:

- `Artisan::call('bakery:sync --|')` offers no options, and
  `Artisan::call(SyncBakeryCommand::class, ['|' => 1])` no argument or
  option keys (the name form does).
- An unknown key (`['--frsh' => 1]`, `['bakeryx' => 1]`) is not reported,
  in `Artisan::call()` or a command's own `$this->call()`. Global options
  (`--verbose`, `-q`, `--no-interaction`) are always allowed.
- Go-to-definition and hover on `'--fresh'` give nothing; they should
  reach the `{--fresh}` entry of the `$signature`.
- Find references from the name inside `$signature = 'bakery:sync …'`
  (and from an option there) returns nothing.
- `app(Schedule::class)->command('nope')` is not a command site, though
  `Schedule::command()` is.

Found by Phoxite's `artisan_tests.rs`.

---

#### L71. Config, translation and Vite reads the string context misses

**Impact: Low-Medium · Complexity: Low-Medium**

- An injected `\Illuminate\Contracts\Config\Repository $config` (or a
  subclass) is no config site: `$config->get('app.nope')` is not checked
  and its keys don't navigate.
- `trans()->get('messages.nope')` is no translation site.
- Keys passed to a `Translator` instance are not checked
  (`$translator->get('messages.nope')`, `choice()`, `string()`). Only
  the concrete `Translator` class declares `string()`; the Laravel LSP
  added it in `eeade57`.
- `Vite::withEntryPoints(['resources/js/nope.js'])` is not checked or
  navigated, while `Vite::asset()` and `Vite::content()` are.
- `'debug' => (bool) env('APP_DEBUG', true)` leaves `config('app.debug')`
  untyped; the cast decides the type (`bool`, `int`, …).

Found by Phoxite's `refs/tests.rs` and `data_tests.rs`.

---

#### L72. Livewire component names outside the tag form

**Impact: Low-Medium · Complexity: Medium**

The component name itself is read only in `<livewire:name>`,
`Route::livewire()` and `Volt::route()`:

- `@livewire('name')` has no completion or go-to-definition, and
  `@livewire('nope')` is not reported.
- `Livewire::test('name')` and `Livewire::visit('name')` have no
  completion or go-to-definition.
- `@livewire('c', ['|'])` and `Livewire::test('c', ['|'])` don't offer
  the component's `mount()` parameters and public properties.
- A tag attribute (`<livewire:c label="x">`, `:start`) doesn't go to its
  property or `mount()` parameter, and the tag has no hover.
- A Livewire view's name (`view('livewire.counter')`) goes only to the
  template, not to the component class that renders it.
  `livewire_component_location()` in `definition/blade_component.rs`
  already finds the class for a component name; offer it as a second
  location for a view under the Livewire view path. The Laravel LSP added
  this in `495cb6e`.

Found by Phoxite's `livewire_tests.rs`.

---

#### L73. Route registrations and route strings the route index misses

**Impact: Medium · Complexity: Medium**

- Laravel ≤ 10's `RouteServiceProvider` groups
  (`Route::prefix('adm')->name('adm.')->group(base_path('routes/admin.php'))`)
  are not followed: the file's routes are known without the group's name
  prefix, and a file outside `routes/` (`app_path('X/routes.php')`) is not
  read at all.
- `Route::has('…')` gets no completion or go-to-definition (and must stay
  unchecked, as an existence test).
- `Route::group(['middleware' => 'nope'], …)` gets no middleware
  completion, navigation or check.
- `Route::resource(...)->only(['|'])`, `->except()` and
  `['except' => …]` don't complete or navigate the resource actions.
- `[BakeryController::class, 'missing']` and an invokable
  `Route::get('/', C::class)` whose class has no `__invoke()` are not
  reported (the `Route::controller()` group form is).
- A route-name hover lacks the HTTP method, URI, action and middleware.

Found by Phoxite's `route_tests.rs`, `controller_tests.rs` and
`refs/tests.rs`.

---

#### L93. `assertViewIs()` and a test's `$this->view()` are not view-name sites

**Impact: Low · Complexity: Low**

```php
$this->get('/')->assertViewIs('home');   // no completion, navigation or check
$this->view('welcome', ['name' => 'Ada']);
```

A view name is read where `view_receiver_method()`
(`symbol_map/extraction/laravel/views.rs`) pairs the method with a
receiver class in `ReceiverClass::targets()`
(`symbol_map/string_keys.rs`): the view factory contract, `Mailable`, and
`MailMessage` for `view()` and `markdown()`. Not covered:

- `Illuminate\Testing\TestResponse::assertViewIs()`;
- `InteractsWithViews::view()`, which a feature test calls as
  `$this->view()` to render a template (the call site should also be
  checked against the view's signature, as `view()` is);
- `MailMessage::text()`, which is read on a `Mailable` only;
- `view()` on an injected `Illuminate\Routing\Router` (its second
  argument), where only the `Route::view()` facade form is read.

Larastan types each of these as `view-string` since `3b73cd5a`, whose
`tests/Integration/data/view-string-signatures.php` lists them.

---

#### L94. Module directories are not read for config, providers and Livewire namespaces

**Impact: Low-Medium · Complexity: Medium**

Modular monoliths (`nwidart/laravel-modules`, or hand-rolled
`app/Modules/*` layouts) keep a service provider, a `config/` folder,
views and Livewire components per module, and register the providers at
run time: nwidart lists them in each module's `module.json`, other setups
in a per-module `composer.json` merged by `composer-merge-plugin`.
PHPantom reads the providers `bootstrap/providers.php` and
`config/app.php` list, the root package's own `extra.laravel.providers`
(`e1ba6655b`) and those vendor packages auto-discover. A module's provider
is none of these, so its `mergeConfigFrom()`, `loadViewsFrom()`,
`loadTranslationsFrom()`, Blade component namespaces and
`Livewire::component()` registrations are never scanned: every
`config('module.key')`, `view('module::page')` and component from a
module is unknown. `Livewire::addNamespace()` is not read even from a
listed provider.

Booting the app or reading the module activator's state is out (see
the philosophy above). A `[laravel.modules]` `paths` setting in
`.phpantom.toml` (globs naming module directories, like
`[laravel.migrations]`) could feed each directory's providers (from
`module.json`, its `composer.json` `extra.laravel.providers`, or
`*ServiceProvider.php` files) into the provider scan, and its
`config/*.php` into the config reader for a module whose provider does
not merge it. (Module migrations are already found: the migration walk
takes every `database/migrations` folder in the workspace.) nwidart's default `Modules/*` could be the fallback when the
package is installed. zed-laravel added the same as an opt-in setting in
`e8b3c818`, with precedence and containment fixes in `4c831276`.

#### L95. String action forms the route index does not yet read

**Impact: Low · Complexity: Low-Medium**

- A short action such as `'C@m'` outside a namespace group can name the
  global class `C` or a controller under a prefix supplied by the file
  loading it. A written `'App\C@m'` can also acquire that prefix. Follow
  the loading group across files (L73) before choosing a target.
- Provider route files outside `routes/` also need the router variable
  that `RouteFileRegistrar` supplies.
- A string naming an invokable controller calls `__invoke`.
- A fluent `->uses('C@m')` replaces the original action. Laravel applies
  the namespace in effect at that call even when the name already starts
  with it.
- Group controller options and resource controllers also take a namespace
  prefix. Preserve the leading backslash on absolute controller names.
- Router macros registered through mixins can have their bodies and calls
  in different files.

---

## Navigation and code actions

Editor features Laravel Idea has that do not live inside a string.

#### L67. Laravel refactoring intentions

**Impact: Low-Medium · Complexity: Medium**

Laravel Idea's intention actions with no counterpart here, grouped
because each is a small, independent code action:

- Convert a pipe-delimited rule string to an array, and a rule to its
  `Rule::` object form.
- Extract an inline `$request->validate([...])` into a new `FormRequest`
  and type-hint it on the action.
- Replace a facade call with an injected dependency (constructor
  property), and back.
- In Blade, toggle `{{ }}` and `{!! !!}`, and extract a selection into a
  new component.

Pick them off individually; none depends on another.

---

#### L75. Eloquent columns and attributes the model reading misses

**Impact: Medium · Complexity: Medium**

- `Attribute::make(get: fn (): string => …)` without an
  `Attribute<…>` docblock leaves the accessor property `mixed`; the
  closure's return type is the property type.
- An untyped `$query` in `scopeX($query)` or a `#[Scope]` method is
  untyped; it is the model's `Builder`.
- `whereRelation('comments', '|')` and `withSum('comments', '|')` don't
  complete or check the related model's columns; a table-qualified
  `where('customers.na|')` doesn't complete.
- `withCount('comments as replies')->first()->replies` is reported as an
  unknown member; it is an `int`.
- Go-to-definition from a column (`$post->content`, a column string)
  reaches nothing; it should reach the migration's `$table->string(…)`.
  `created_at` goes to `Model.php` instead of `timestamps()`.
- `DB::table('…')` doesn't complete table names, nor its columns after.
- `$hidden`, `$appends` and `$fillable` don't complete column and
  accessor names, and an `$appends` entry naming a column or nothing is
  not reported (one with no accessor throws at run time).
- An `enum()` column is typed `string`, not its values.
- `foreignIdFor()` columns are not read from migrations.
- An accessor's `Attribute<TGet, TSet>` get type does not replace the
  column's.
- An `As*` class cast is not nullable when its column is.
- A custom cast on a date column is not nullable when the column is.
- The `object` cast is typed `object`, not `stdClass`.
- A model without timestamps still types `created_at` as a date.

Found by Phoxite's `eloquent_tests.rs` and the plain-PHP navigation
tests. The column types are from Larastan's type tests
(`tests/larastan/`).

---

#### L76. Validation and auth names the string context misses

**Impact: Low-Medium · Complexity: Low-Medium**

- `Rule::exists('…')` and `Rule::unique('posts', '…')` arguments don't
  complete or navigate tables and columns.
- Rules passed through `Validator::make($data, $this->rules())` or
  `validator(...)` are not read as rule strings.
- A FormRequest's validated fields are not offered as magic properties,
  on the request or on `$request` after `validate()`.
- `Password::broker('…')` doesn't complete from `config/auth.php` and an
  unknown broker is not reported.
- `Gate::guessPolicyNamesUsing(...)` is ignored when finding a model's
  policy.

Found by Phoxite's `validation_tests.rs` and `auth_tests.rs`.

---

#### L96. Validation rules declared outside `rules()` and `validate()`

**Impact: Medium · Complexity: Low-Medium**

```php
class Profile extends \Livewire\Component
{
    #[Validate('required|email')]
    public string $email = '';

    protected $rules = ['name' => 'required|min:3'];

    public function save(): void
    {
        $this->validateOnly('email');
    }
}

// Laravel's starter kits
'password' => $this->passwordRules(),
```

Rule names complete and hover where `src/laravel/virtual_members/validation_strings/context.rs`
finds a rules array: a `rules()`, `messages()` or `attributes()` method,
`validate()`, `validateWithBag()`, `sometimes()` and `Validator::make()`.
These are not read:

- On a Livewire component or `Form`: the first or `rule:` argument of
  `#[Validate]` and `#[Rule]`, a `$rules` property, and `validateOnly()`.
- A method whose returned array lands in a rules position (a field's
  value, a spread, or the whole rules argument), such as the starter
  kits' `passwordRules()` and `profileRules()`. Follow `$this`, `self`,
  `static` and named-class calls to the method, across files.

Tusk PHP covers both (`internal/framework/laravel/validation_helpers.go`,
with tests in `validation_helpers_test.go` and `validation_test.go`).

---

#### L78. A config key that names a whole file

**Impact: Low · Complexity: Low-Medium**

```php
$connections = config('database');   // config/database.php
```

A key without a dot names a whole config file, and the read returns the
array the file returns. The key is accepted, but it has no hover, does
not go to the file, and does not complete, since a dotless read gets no
string-key span (`push_laravel_string_span` in
`src/symbol_map/extraction/laravel/spans.rs`). Give it one: definition
lands on the file's `return`, hover shows the file, find references on
it lists the reads of the whole file, and a name with no file behind it
(in `config/`, a provider's merged config, or the framework's defaults)
is reported like any other unknown key.

---

## Types Larastan reads

Larastan's type and rule tests are ported in `tests/larastan/`. The items
below are what they found PHPantom does not do yet; each gap there is an
assertion or expected error marked `// SKIP:` with the reason a bullet
here names.

#### L79. Larastan's `model-property`, `builder-of`, `collection-of` and `relation-of` types are not read

**Impact: Low-Medium · Complexity: Medium**

```php
/** @param model-property<User> $column */
function sortBy(string $column) {}

/** @return builder-of<User> */
function query() {}          // Builder<User>, or the model's custom builder
```

Larastan adds four types of its own: `model-property<M>` (a string naming
one of the model's attributes), and `builder-of<M>`, `collection-of<M>`
and `relation-of<M>`, which name the builder, collection or relation a
model uses, its custom class included. Code written for Larastan uses them
in docblocks, and PHPantom reads them as unknown classes. Expand
`builder-of` and `collection-of` to the class the model's customisation
(L80) picks, `relation-of` to the relation union, and `model-property` to
`string`, with completion and a check against the model's attributes
where it is a parameter. Each fixture that uses them is marked with the
`// SKIP:` reason that names the four types.

#### L80. A model's custom collection and builder where the framework returns the base class

**Impact: Medium · Complexity: Medium**

```php
#[CollectedBy(AccountCollection::class)]
class Account extends Model {}

Account::find([1, 2]);                        // Collection<int, Account>, should be AccountCollection
Account::query()->paginate()->getCollection(); // same
$posts->toQuery();                            // Builder<Post>, should be PostBuilder<Post>
```

The framework declares `find()`, `findMany()`, `paginate()`'s
collection, a relation's `get()` and friends as returning
`Eloquent\Collection` and `Eloquent\Builder`, but at runtime each is the
model's `newCollection()` or `newEloquentBuilder()`. PHPantom substitutes
a custom class in some places (`all()`, `get()`, `query()`) and not in
others. Substitute it wherever the framework returns the base class for
that model's rows, through relations, paginators, `toQuery()` and
`newQueryWithoutRelationships()` too. The SKIP reasons:

- a model's custom collection is not substituted where the framework
  returns `Eloquent\Collection`;
- a model's custom builder is not substituted where the framework returns
  `Eloquent\Builder`;
- the collection type a model's `newCollection()` declares is not used
  (a `@return` naming an intersection or a generic of its own);
- `map()` on an Eloquent collection is not narrowed by whether the
  callback returns models: Laravel declares
  `Support\Collection<…>|static<…>`, and `map()` returns `static` only
  when every value is a model;
- `setCollection()` does not retype the paginator (its
  `@phpstan-this-out` is not applied).

#### L81. Macros PHPantom types wrongly or not at all

**Impact: Medium · Complexity: Medium**

```php
Collection::macro('firstActive', fn () => $this->first());
Mailable::macro('withTag', function () { return $this; });
Str::macro('trimmed', 'trim');

$users->firstActive();   // mixed, should be User|null
$mail->withTag();        // Mailable, should be the receiver (WelcomeMail)
Str::trimmed(' a ');     // mixed, should be string
```

Macros registered with a closure are found, and the closure's declared
return type is used. What is missing:

- a macro returning `$this` is typed as the class it is registered on,
  not the receiver;
- a macro's return is not inferred from its closure body against the
  receiver (`$this` in the body is the receiver, so `$this->first()` on
  `Collection<int, User>` is `User|null`);
- a macro registered as a callable string, array or first-class callable
  is not typed (`'trim'`, `[$this, 'method']`, `strlen(...)`);
- a guard macro is not reached through the `Auth` facade;
- a call a class forwards through `__call` is not typed from the class it
  forwards to (`Http\Client\Factory` to `PendingRequest`, `Process\Factory`
  to `PendingProcess`, `Log` to its logger);
- dynamic calls on a `Fluent` are not typed as the fluent.

#### L82. `toArray()`, `attributesToArray()` and `only()` are not typed from the model's attributes

**Impact: Low-Medium · Complexity: Medium**

```php
$user->only('name', 'email');   // array<string, mixed>, should be array{name: string, email: string}
$user->toArray()['name'];       // mixed, should be string
```

The attributes a model serializes are known: its columns and casts, with
`$hidden` and `$visible` applied and `$appends` added, each cast written
the way it serializes (a date as a string, an enum as its value, an
`Arrayable` as its array). Type `attributesToArray()` and `toArray()` as
that shape, open (`...<string, mixed>`), and `only()` as the shape of the
names it is given, unless the model overrides the method.

#### L83. Console command arguments and options are not read from the signature

**Impact: Medium · Complexity: Medium**

```php
protected $signature = 'mail:send {user} {--queue=}';

$this->argument();          // array<string, mixed>, should be array{user: string}
$this->option('queue');     // string|null already; option('help') should be bool
```

`argument($name)` and `option($name)` are typed from the signature; the
argument-less forms, which return every argument or option, and the
options Artisan gives every command (`help`, `verbose`, …) are not.
Marked `// SKIP: console arguments and options
are not read from the command signature`.

#### L84. Guards and the authenticated user are not read from `config/auth.php`

**Impact: Medium · Complexity: Medium**

```php
Auth::user();               // User|null, should be every provider model: Admin|User|null
Auth::guard('admin')->user(); // User|null, should be Admin|null
Auth::guard('web');         // Guard|StatefulGuard, should be SessionGuard
```

`config/auth.php` names each guard's driver and provider, and each
provider's model. Type `auth()`, `Auth::guard($name)`,
`$request->user($guard)` and `user()` on a guard from it, the default
guard when none is named, and fan out to every provider's model where the
guard is unknown (see the Laravel resolution philosophy: no booting, fan
out when unsure).

#### L85. Laravel return types an argument decides

**Impact: Medium · Complexity: Medium**

Larastan narrows a list of framework methods by their arguments, as
PHPStan's Symfony extension does for Symfony (T52). The ported fixtures
mark each one PHPantom lacks with one of these reasons:

- `// SKIP: Laravel return types an argument decides`: `Benchmark::measure()`
  by whether it is given one closure or many, `app()->make()` of a
  `class-string<Model>` variable, `app()->environment()` with and without
  names, `Event::dispatch()` by `$halt`, `Http::async()` returning a
  `LazyPromise`, `Str::replace()` by its subject, `Date::create()`, a
  `config()` default when the key is missing, `$route->middleware()`,
  `User::factory($count)`, and `mapWithKeys()` by the callback's
  declared array;
- request input accessors are not typed from the arguments (`file()`,
  `route()`, `server()`, `post()`, `query()`, `header()` with and without
  a key, and `FormRequest::safe($keys)` and `validated()`);
- `env()` is not typed from its default;
- `literal()` is not typed from its arguments;
- `optional()` does not pass the value's members through;
- Redis facade calls are not typed by the configured client
  (`config/database.php`'s `redis.client`: PhpRedis or Predis);
- array access on the application is not typed from the container binding
  (`$app['auth']`);
- `trans()` and `__()` are typed with an array of values instead of
  `array`;
- `view()->exists()` does not narrow the view name;
- `TestComponent` does not forward to the component it wraps;
- a method the framework implements but its contract does not declare is
  not found (`isLocal()` on the `Application` contract, `ageFlashData()`
  on `Session`, `makeWith()`, `valid()` on a validator);
- `Config::collection()` is not typed from the config value;
- `Arr::get()` and `Arr::pull()` are not typed from a dotted key into a
  shape, and `Arr::get()` keys are not checked against the array's shape;
- `Arr::map()` and `Arr::mapWithKeys()` are not typed from the callback.

Where a rule fits a conditional return type, write it as a declarative
patch on the vendor class (`virtual_members/laravel/patches.rs`) rather
than as code.

#### L86. Config values the file computes

**Impact: Low · Complexity: Low-Medium**

```php
// config/scopevars.php
$hosts = explode(',', 'a,b');
return ['hosts' => $hosts];
```

A config value is typed from the literal the file returns. A value built
from the file's own variables, closures, conditions or other config reads
is `mixed`; it should be typed by running the same expression resolution
over the file. Also, a config file two directories deep
(`config/nested/deep/leaf.php`, read as `nested.deep.leaf`) is not read.
Marked `// SKIP: a config value computed from the file's variables,
closures or conditions is not typed` and `// SKIP: a config file two
directories deep is not read`.

#### L87. Eloquent builder and relation types

**Impact: Medium · Complexity: Medium**

- The builder a `where()` closure receives does not follow the other
  arguments: with an operator or a value it is a fresh `Query\Builder`
  (a subquery), without them the Eloquent builder.
- The `$query` a `firstWhere()` closure receives is not typed.
- The relation an eager-load closure receives is not typed
  (`with(['posts' => fn ($relation) => …])`).
- Dynamic `whereX()` calls on the query builder are not typed.
- Query builder aggregates are not typed (`sum()`, `avg()` of an
  expression).
- Calls the Eloquent builder passes through to the query builder keep the
  Eloquent builder (`aggregate()`, `existsOr()`, `rawValue()`, `max()`).
- A scope declared `void` is not typed as returning the builder.
- `restore()` on a builder is typed as the builder, not `int`.
- `withTrashed()` and friends on a relation are not found.
- `orWhere->scope()` and friends lose the builder's model.
- A method returning a union of relations is not typed as their related
  models, and a relation declared as a union of through relations is not
  narrowed.
- A `BelongsTo` relation with `withDefault()` is not typed as
  non-nullable.
- A `*_count` property of a camelCase or `Syncable` relation is not
  typed.
- A subclass's factory is not found by its own name when the parent
  declares one.
- Eloquent getters are typed as the framework's plain arrays
  (`getCasts()`, `getAppends()`, …), where the model's declarations give
  their keys.
- The pivot accessor template in a `BelongsToMany` result's object shape
  (`Role&object{pivot: Pivot}`) is not substituted, so `find()`,
  `findOrFail()` and `paginate()` on the relation lose their type.
- A static call on a `class-string<TModel>` variable, or on a `TModel`
  object, is not resolved (`$modelClass::findOrFail(1)`,
  `$modelClass::where(…)->first()`). T86 is the call that resolves but to
  the bound.

#### L88. Collection types

**Impact: Medium · Complexity: Medium**

- `filter()`, `reject()` and `whereNotNull()` do not narrow a
  collection's values (no callback removes falsy values, a callback
  asserting a type narrows to it).
- `concat()`, `flatMap()` and `shuffle()` keep the collection's key type:
  `concat()` adds `int` keys, and `flatMap()`, `shuffle()` and
  `multiply()` reindex.
- `pad()` and `zip()` do not union the added values; `combine()` and
  `zip()` take the wrong template.
- `sliding()`, `split()` and `splitIn()` on a non-generic collection are
  typed generic.
- `pluck()` keys are typed `int`.
- `find()` on an Eloquent collection with a model argument is typed as a
  collection: Laravel's conditional return treats a model as `Arrayable`,
  but `find()` reads its key and returns the model.
- `min()`, `max()` and `avg()` through a higher-order proxy are nullable
  or untyped, and a higher-order collection proxy is not typed from the
  call it forwards (`$users->each->…` returns the collection).
- `collect()` of a scalar or an empty array is not typed.
- The key a `groupBy()` result's `map()` callback receives keeps literal
  keys.
- `when()` and `unless()` with a closure are not typed from the closure.
- An empty collection or an untyped closure parameter is not typed from
  its later use (Larastan's bleeding-edge inference).

#### L89. Relation names the relation check misses

**Impact: Low-Medium · Complexity: Low-Medium**

`invalid_eloquent_relation` checks the relation names `with()`, `has()`,
`whereHas()` and their kin are given. It misses:

- relation names in a model's `$with` and `$withCount` are not checked;
- relation names passed to the aggregate, morph and some `load*()`
  methods are not checked (`loadCount()`, `loadSum()`, `withMax()`,
  `hasMorph()`, `whereMorphRelation()`, …), nor an `as` alias or a
  counted path in them;
- relation paths `whereRelation()` takes are not checked;
- relation names passed through an array-typed variable are not checked;
- a relation name paired with a callback is not taken verbatim, column
  list included (`with(['accounts:id' => fn …])` names a relation
  `accounts:id`, which does not exist);
- a model method that is not a relation is accepted as one
  (`load('save')`).

#### L90. `dispatch()` arguments are not checked against the job's or event's constructor

**Impact: Medium · Complexity: Low-Medium**

```php
class SendMail { use Dispatchable; public function __construct(string $to, int $tries) {} }

SendMail::dispatch(5);   // no diagnostic: too few arguments, wrong type
```

`Dispatchable::dispatch(...$arguments)` and its `dispatchIf()`,
`dispatchSync()` and kin, and an event's `dispatch()`, pass their
arguments to the class's constructor. Check them the way a `new`
expression's are (count and types), reporting on the `dispatch()` call,
and a class without a constructor dispatched with arguments.

---

## Filament

#### L97. Closure parameters Filament injects by name are untyped

**Impact: Medium · Complexity: Medium**

```php
TextColumn::make('country')
    ->getStateUsing(fn ($record) => $record->addresses->first());  // $record: nothing, should be Customer

TextInput::make('slug')
    ->afterStateUpdated(fn ($get, $set, $state) => …);             // $get, $set: nothing
```

Filament calls a configuration closure through `evaluate()`, which fills
each parameter by its name (`resolveDefaultClosureDependencyForEvaluationByName()`,
a `match` over literal names on each component, column, filter, action and
schema class) or by its type. An untyped `$record`, `$state`, `$get`,
`$set`, `$livewire`, `$component` or `$table` therefore has no type, though
it is the most common way Filament's own docs and the demo app write them.
Two parts:

- Read the `match` arms statically for the class the closure is passed to
  (the receiver of the call), through the shared resolver, so `$get` is
  `Get`, `$livewire` the Livewire component and `$record` `Model|array|null`.
  This holds for any package that copies the pattern.
- Narrow `$record` to the resource's model: the `protected static ?string
  $model = Order::class` of the resource the code belongs to, reached from
  a resource, its pages (`$resource`), a relation manager (its relationship
  on the owner's model), or a table or form class the resource's `table()`
  or `form()` calls. Stop at one resource: pages naming each other's
  `$resource` must not recurse.

Tusk PHP built both (6a36cd3, dcb4841). Its Filament benchmark suite has
no case for them yet; expect one.

#### L98. Field names in Filament's `$get()` and `$set()`

**Impact: Low-Medium · Complexity: Medium**

```php
DatePicker::make('startDate'),
DatePicker::make('endDate')
    ->minDate(fn (Get $get) => $get('startDate'));   // no completion, no go to definition
```

The path given to a `Get` or `Set` utility names a field of the same form:
the first argument of a `make()` call in the schema. Complete those names,
go to the `make()` call, and follow `../` steps out of a repeater to the
enclosing schema. Tusk PHP does this within the file (1254a28).

## Test suites and benchmarks

No outstanding items.

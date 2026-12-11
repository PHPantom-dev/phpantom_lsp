# PHPantom — laravel-ide-helper

`barryvdh/laravel-ide-helper` writes `@method` and `@property` tags into
model docblocks (`ide-helper:models --write`). PHPantom reads those tags
like any other PHPDoc, and does not generate or depend on them: the type
engine already reads models natively. Some of the tags are wrong, and
taking a wrong tag at its word produces wrong types downstream. The
answer is to report the tag and offer to fix it, not to quietly prefer
our own reading over it. The items below are about recognising what
ide-helper writes and helping users clean it up.

When `composer.json` lists ide-helper, PHPantom shows a notice at
startup saying it is not needed and degrades the types
(`[laravel] ide-helper-notice` turns it off). A notice cannot point at
the tags themselves, which is what the items here are for.

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## IH1. An `@method` tag that breaks the method it redeclares

**Impact: Medium-High · Complexity: Medium**

```php
/**
 * @method static Builder|User query()              // ide-helper 2.x
 * @method static Builder<static>|User newQuery()   // ide-helper 3.x
 */
class User extends Model {}

User::query()->get();                         // Collection<int, Model>
User::query()->each(fn (User $u) => $u->delete()); // reported as a type error
```

ide-helper writes a tag for `query`, `newQuery` and `newModelQuery` on
every model (`ModelsCommand.php`, the `write_query_methods` branch). The
tag redeclares a method `Model` already declares as returning
`Builder<static>`, and it widens it: `query()` never returns a `User`,
the `|User` is there only so PhpStorm offers the model's methods on the
builder, and in 2.x the bare `Builder` erases the model to its
`Model` bound. Read as written, the tag says `query()->get()` is a
`Collection<int, Model>`, which is what PHPantom reports, and the
downstream type errors (#623) are the tag's fault. Regenerating with 3.x
does not help, since it still writes the `|User`.

Report an `@method` tag whose return type is not a subtype of the
inherited method's return type, the same contract
`diagnostics/incompatible_override.rs` checks for native return types
(it skips virtual methods today). The check is not specific to
ide-helper: the `|User` member alone fails it, without any reasoning
about generics, and a hand-written tag that widens an inherited method
is wrong the same way. Severity Warning, since a project that uses
ide-helper gets three per model.

A quick fix removes the tag when the inherited declaration already says
the right thing (it does for all three query methods), and a
`phpantom_lsp fix` rule does the same across a project. The diagnostic
message should mention `ide-helper.write_query_methods = false`, which
stops ide-helper writing the tags again on the next run.

The `SoftDeletes` tags are the same case. ide-helper writes
`@method static Builder<static>|User withTrashed(...)` (and
`onlyTrashed`, `withoutTrashed`) on every soft-deleting model, and since
Laravel 11.15 the `SoftDeletes` trait declares all three itself as
`Builder<static>`. The tags widen a method the class already has, so
the same check and fix cover them, as long as the check compares
against the trait's `@method` tags and not only native declarations.
There is no config switch for these, so the message can only offer the
fix.

## IH2. The `@mixin` that `--write-mixin` adds names a class PHPantom does not read

**Impact: Medium-High · Complexity: Medium**

```php
/**
 * @mixin IdeHelperUser
 */
class User extends Model {}   // Class App\Models\IdeHelperUser not found
```

`ide-helper:models --write-mixin` (`-M`) keeps the tags out of the
model: it writes them onto a class `IdeHelper{Model}` in
`_ide_helper_models.php`, in the model's namespace, and adds only
`@mixin IdeHelper{Model}` to the model itself. PHPantom skips
`_ide_helper_models.php` by default, so in a project that uses this
mode every model reports `unknown_class` on its docblock, at Error
severity. Measured on a scratch model in `examples/laravel`.

The report is accurate (the file is skipped on purpose and should stay
skipped), but it does not tell the user why or what to do. Two parts:

- The message should say the class is declared only in a file PHPantom
  skips. That needs the scanner to note which names the default-excluded
  files declare without indexing them, so it is a statement of fact and
  not a match on the `IdeHelper` prefix.
- A quick fix and a `phpantom_lsp fix` rule remove the tag. The message
  can point at `ide-helper:models --nowrite` (`-N`), which writes the
  same file without touching the models at all: the mode to suggest to
  a team that keeps ide-helper for another editor.

## IH3. Upstream: changes to propose to laravel-ide-helper

**Impact: Medium · Complexity: Low**

Two of the wrong tags are wrong for every tool that reads PHPDoc (PHPStan
and Psalm read `@method` and `@property` the same way PHPantom does),
so they are worth fixing at the source. Search the ide-helper issue
tracker for earlier discussion before opening anything.

- **A `decimal` cast is typed `numeric`.** `castPropertiesType()` maps
  the cast to `numeric`, but `HasAttributes::asDecimal()` always returns
  a string, so the tag should say `numeric-string`. The raw `decimal`
  column mapping in `getPropertiesFromTable()` is a different case:
  without a cast the value depends on the PDO driver (SQLite gives a
  number), so `numeric` is defensible there. This is a small, clear bug
  fix with snapshot tests to update.
- **The `query()` and `SoftDeletes` tags restate the framework.**
  ide-helper requires Laravel 11.15 or later, and 11.15 is the release
  that declared `query()`, `newQuery()`, `newModelQuery()` and the three
  `SoftDeletes` methods as `Builder<static>`. The tags ide-helper writes
  for them add only the `|User` member, which is false, and it is what
  breaks typed callbacks (`->each(fn (User $u) => ...)`) in every
  analyser. The `|User` exists so PhpStorm offers the model's scopes on
  the builder, so the proposal has to keep that working. Check what
  PhpStorm does with the framework's own `Builder<static>` before
  proposing to drop the tags or change the `write_query_methods`
  default. Writing the model's scopes onto the builder side, so the
  union is not needed, is the shape to look for.

## IH4. A generated `@property` tag outlives the column it describes

**Impact: Medium · Complexity: Medium**

ide-helper writes model tags once and they are committed. When a
migration later drops or renames a column, the tag stays, and since
PHPantom reads it like any other tag, `$user->old_column` raises
nothing. Without the tag, the read would be reported as an unknown
property.

Report a `@property` tag (Hint severity) on a model whose table
PHPantom knows completely, from migrations that create it or a schema
dump, when no column, cast, accessor, relationship or `*_count`
property backs the name. A table PHPantom only partly knows (the
migrations do not create it, or the project reads its schema from the
database) is skipped, since its columns cannot be listed. The quick fix
removes the tag. Not specific to ide-helper: a hand-written tag goes
stale the same way.

## IH5. Remove the generated tags PHPantom already derives

**Impact: Medium · Complexity: Medium-High**

The way off ide-helper is to delete what it wrote, but a user cannot
tell which tags carry information PHPantom lacks (a column only the
database has, a type from a `model_hooks` hook) and which restate what
PHPantom reads from the model. Add a code action on a model's docblock
and a `phpantom_lsp fix` rule that remove each `@property`,
`@property-read`, `@property-write` and `@method` tag whose type is the
same as, or wider than, what the Laravel provider synthesizes for that
member without the tag. A tag that is narrower, or names a member the
provider does not produce, is kept, and the fix reports how many were
kept so the user can look at those.

The comparison needs the provider's output for the class before the
docblock tags are merged, which the merge in `virtual_members` does not
keep today.

## IH6. ide-helper patched the framework's `Model` class

**Impact: Low · Complexity: Low**

`ide-helper:eloquent`, and `ide-helper:models` with
`write_eloquent_model_mixins` enabled, edit
`vendor/laravel/framework/.../Eloquent/Model.php` to add
`@mixin \Eloquent`, `@mixin \Illuminate\Database\Eloquent\Builder` and
`@mixin \Illuminate\Database\Query\Builder`.

PHPantom does not need them: the Laravel provider already forwards the
builder's methods to the model, statically and on instances, with
`$this` mapped to the model's own builder. With the patch applied to
`examples/laravel`, every forwarded call resolved to the same type as
without it, and `analyze` reported nothing new. What the mixins add is
the builders' properties, which Eloquent does not forward (`$user->wheres`
reads an attribute): 33 extra completions on a model instance, such as
`wheres`, `bindings`, `joins`, `grammar`, and the `orWhere`/`whereNot`
higher-order proxies, plus `__clone()`.

When the startup check finds the `Query\Builder` mixin on the vendor
`Model`, add a line to the ide-helper notice saying the framework was
patched and that `composer reinstall laravel/framework` restores it.

The framework itself carried the two builder mixins in 5.4.29 to 5.4.x
and dropped them in 5.5 (laravel/framework#21183): with ide-helper's
`\Eloquent` stub declaring the same methods as static, PhpStorm warned
"Non-static method 'where' should not be called statically" on every
`User::where()`. The last report in barryvdh/laravel-ide-helper#541 says
PhpStorm 2022.2 still warned. Intelephense supports `@mixin` only with
a licence (its changelog marks it Premium since 1.7.0), so an unlicensed
1.18.5 shows nothing either way: with the tag on `Model`, with
ide-helper's `\Eloquent` stub as well, or with neither, its completion,
hover and diagnostics on a model came out the same. Its changelog does
list `@mixin` template types "when using Laravel 11" (1.13.0) and has a
"non-static method called statically" check, so a licensed run of the
same probe is needed.
If neither a current PhpStorm nor licensed Intelephense warns, a single `@mixin \Illuminate\Database\Eloquent\Builder<static>`
on `Model` (the builder already mixes in the query builder, and
`Relation` carries the same tag today) could go upstream, and this item
would shrink to the case where ide-helper adds `\Eloquent` on top. The
mixin would also carry the builders' properties, as above, which
upstream should hear about.

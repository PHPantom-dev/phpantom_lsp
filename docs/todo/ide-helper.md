# PHPantom — laravel-ide-helper

`barryvdh/laravel-ide-helper` writes `@method` and `@property` tags into
model docblocks (`ide-helper:models --write`). PHPantom reads those tags
like any other PHPDoc, and does not generate or depend on them: the type
engine already reads models natively. Some of the tags are wrong, and
taking a wrong tag at its word produces wrong types downstream. The
answer is to report the tag and offer to fix it, not to quietly prefer
our own reading over it. The items below are about recognising what
ide-helper writes and helping users clean it up.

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

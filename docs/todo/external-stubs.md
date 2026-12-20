# PHPantom — External Stubs

This document covers how PHPantom can support external PHP stub files
beyond the built-in phpstorm-stubs embedded in the binary. External
stubs let users get type information for PHP extensions, framework
helpers, and IDE-specific annotations that the bundled stubs don't
cover or that the user wants to override.

Items are ordered by **impact** (descending), then **complexity** (ascending)
within the same impact tier.

| Label      | Scale                                                                                                                  |
| ---------- | ---------------------------------------------------------------------------------------------------------------------- |
| **Impact** | **Critical**, **High**, **Medium-High**, **Medium**, **Low-Medium**, **Low**                                           |
| **Complexity** | **Low** (mechanical/boilerplate, no design decisions), **Medium** (self-contained, follows an existing pattern), **Medium-High** (spans modules, some new design), **High** (shared/core subsystem, correctness or performance tradeoffs), **Very High** (cross-cutting architecture, wide blast radius) |

---

## Current state

PHPantom embeds JetBrains phpstorm-stubs at compile time via
`build.rs`. The stubs are baked into the binary as static string
arrays and indexed by class, function, and constant name. Stub files
are parsed lazily on first access and cached under `phpantom-stub://`
URIs, and `src/stub_patches/` corrects or enriches individual
declarations after parsing (templates on the SPL iterator wrappers,
precise return types for many functions).

Built-in names otherwise resolve to the embedded stubs. In
`find_or_load_class`, Phase 0.5 sends any global-namespace class the
embedded stubs know straight to the stub, ahead of the classmap and
PSR-4, so a conditional polyfill in vendor cannot shadow it. Likewise,
an unguarded redeclaration of a built-in function in a project or
vendor file is skipped at parse time, because per-function signature
packages (`phpstan/php-8-stubs` and similar) are less precise than the
embedded stubs plus patches. Those guards are about incidental
redeclarations in ordinary project and vendor code (polyfills,
signature packages pulled in as dependencies).

A deliberate stub source is different: it is how a user overrides
internals, so it wins. Three exist today, the `[stubs] paths` of
`.phpantom.toml`, the stub packages Composer installed, and the stub
directory an editor extension passes as
`initializationOptions.stubs.path` (`src/indexing/stub_paths.rs`). All
are scanned into one `ExternalStubIndex`, the `[stubs]` paths first,
then the Composer packages, and the editor's directory last, first
declaration wins, with a directory holding `PhpStormStubsMap.php` read
from the map instead of scanned. The
class, function and constant lookups consult that index before anything
else (`src/resolution/external_stubs.rs`), so a stub declaration wins
over project code, vendor code, and the embedded stubs alike. A stub
function or constant replaces the other declarations; a stub class is
laid over the one found elsewhere, correcting the members it declares
and keeping the rest (`src/resolution/class_overrides.rs`). The embedded
copy of a built-in a phpstorm-stubs checkout overrides is never read. A stub file is
parsed under its own `file://` URI (so go-to-definition lands in it and
the watcher's re-parse covers it), is registered as library code (so it
is never analysed, renamed into, or searched for references), and gets
no `src/stub_patches/` corrections unless it is a phpstorm-stubs
checkout, which has the embedded copy's gaps. The index is rebuilt
whole, dropping everything parsed from the old and new stub files,
whenever the paths change, a file under one changes, or `composer.lock`
changes.

A Composer package is a stub package when its name is
`jetbrains/phpstorm-stubs`, matches `php-stubs/*` or `*-stubs`, or its
`type` is `phpstorm-stubs` or `php-stubs` (`src/composer/installed.rs`),
except `phpstan/php-8-stubs` (signature-only declarations of every
built-in function, less precise than the embedded stubs) and
`php-stubs/generator` (a tool). Each Composer project of the workspace,
monorepo subprojects included, contributes its own. An installed
`jetbrains/phpstorm-stubs` is therefore what go-to-definition on a
built-in lands in.

What is still missing:

- **Version lag** for anyone not pointing a stub path at newer stubs:
  the embedded stubs are pinned to whatever version of phpstorm-stubs
  was installed when the binary was built.

---

## Where stubs fit among the indexing settings

PHPStan, Psalm, PhpStorm, and Intelephense all give a path one of the
same three roles, plus a way to skip it:

| Role | PHPStan | Psalm | PhpStorm | Intelephense |
| ---- | ------- | ----- | -------- | ------------ |
| Project code: indexed and reported on | `paths` | `<projectFiles>` | content roots | the workspace |
| Library code: indexed, not reported on or edited | `scanFiles`, `scanDirectories` | `<extraFiles>` | Include Path | `environment.includePaths` |
| Overrides: declarations that win | `stubFiles` | `<stubs>` | custom stubs path | `stubs` |
| Skipped | `excludePaths` | `<ignoreFiles>` | Excluded | `files.exclude` |

PHPantom covers the same roles with three user-facing keys, and finds
everything else on its own:

- **`[indexing] exclude`** skips. A `!` only undoes the project's own
  patterns.
- **`[indexing] include`** brings back what the workspace scan skips by
  default (hidden, gitignored, the laravel-ide-helper files). Where the
  path lives picks the role: inside the workspace it is project code,
  outside it is library code, registered like a vendor directory. That
  is what stands in for a separate `scanDirectories` key. Included paths
  fill gaps and never win over a declaration found elsewhere.
- **`[stubs] paths`** is the only way to make a declaration win.

Composer stub packages, the editor's stub directory, sibling editor
folders, and Drupal's web root are detected or forwarded, never typed by
the user. Keep it that way: every new source of PHP should map onto one
of the three roles rather than add a fourth key with its own semantics.

---

## Stub sources (in priority order)

When the same symbol is defined by multiple sources, the first source
wins:

1. **`.phpantom.toml` `[stubs] paths`**, in the order written. An
   explicit choice for this project, so it wins over everything.
2. **Composer stub packages**, from the vendor directory of each
   Composer project, in `installed.json` order.
3. **The editor's stub directory** (`initializationOptions.stubs.path`).
   An extension's bundled stubs, below the project's own choices.
4. **PHPantom's override stubs** (`overrides/`, embedded at build time).
   Corrections of framework declarations, laid over a class wherever a
   project has it, including a class only a stub package declares. They
   only correct members the class declares.
5. **Embedded stubs.** The final fallback, not in the stub index; every
   other source overrides them. When PHPantom is built without embedded
   stubs, this source is empty.

Sources 1 to 3 win over project and vendor code too. A stub function or
constant replaces every other declaration of its name. A stub class is
laid over the declaration found outside the stub paths: the members it
declares take its types and keep the real signature and location, the
members it leaves out stay, and a member only it declares is added.

---

## Open questions

### How does this interact with the classmap?

External stub packages installed via Composer may appear in the
classmap (`autoload_classmap.php`). This is fine: the classmap feeds
`fqn_uri_index`, which Phase 1 of `find_or_load_class` consults, and any class
found there is parsed and cached normally. The stub index serves as a
parallel discovery path for stub packages that are `require-dev`
dependencies (which may not be in the classmap if the user ran
`composer install --no-dev` in production).

In practice, most stub packages declare their classes in
`autoload.classmap` in their own `composer.json`, so they do appear
in the generated classmap. The stub index provides a safety net and is
also needed for function and constant stubs (which the classmap does
not cover).

### What about `phpstan-extension-installer` and PHPStan config?

Some projects configure stub files through `phpstan.neon`:

```neon
parameters:
    stubFiles:
        - stubs/MyCustomStub.php
```

Reading PHPStan config is out of scope. PHPantom is not PHPStan and
does not derive its settings from other tools' configuration. If users
want PHPantom to see these stubs, they can add the path to
`[stubs] paths` in `.phpantom.toml`.

### Building without embedded stubs

The `build.rs` script already handles a missing `stubs/` directory
gracefully by generating empty arrays. If the automatic GitHub
fetch fails (e.g. no network access during the build), the binary
compiles and runs normally; it just has no built-in fallback for
PHP standard library symbols.

For this to work, stubs must come from another source. The most
reliable combinations:

- The editor extension passes its bundled stubs as
  `initializationOptions.stubs.path`.
- The user points at stubs via `.phpantom.toml` `[stubs] paths`.
- The user's project has `jetbrains/phpstorm-stubs` in Composer.

Any of these is sufficient. Without any external stubs and without
embedded stubs, built-in symbols would be invisible.

---

## Summary

| #   | Goal                                                      | Complexity  | Dependencies                                       |
| --- | --------------------------------------------------------- | ----------- | -------------------------------------------------- |
| E11 | Update the embedded phpstorm-stubs                        | Low         | None                                               |
| E10 | Move the phpstorm-stubs and third-party patches to override stubs | Medium | None                                         |

The priority order (`.phpantom.toml` > Composer > editor > PHPantom's
overrides > embedded)
ensures the user's explicit choices always win. Most users never
touch `.phpantom.toml` and will get stubs through Composer (automatic)
or their editor extension (transparent). The toml paths exist for
overrides, non-Composer projects, and edge cases.

---

## E11. Update the embedded phpstorm-stubs

**Impact: Low-Medium · Complexity: Low**

`stubs.lock` has pinned the same JetBrains/phpstorm-stubs commit since
2026-10-12, so 1.1.0 and 1.2.0 both shipped with it. Run
`scripts/update-stubs.sh` to move it to the latest upstream `master`,
then run the full suite and `analyze` on the `examples/` projects and
`projects/*`. Diagnostic counts that change are either upstream fixes
or new conflicts with `src/stub_patches/`. A patch whose correction
upstream now makes is removed, and a patch that no longer applies is
fixed against the new declaration.

If E8's PHP 8.6 additions go into the `AJenbo/phpstorm-stubs` fork
first, pin the fork instead so both land in one bump.

---

## E10. Move the phpstorm-stubs and third-party patches to override stubs

**Impact: Low · Complexity: Medium**

Override stubs (`overrides/`, `src/resolution/class_overrides.rs`)
replaced the Laravel and Mockery corrections a declaration can express.
The patches in `src/stub_patches/` are the next candidates:

- **Third-party classes.** Drupal's URL methods (`Url::toString()`,
  `generateFromRoute()`, `assemble()`), whose conditional return keys on
  `$collect_bubbleable_metadata`, and the method template on a query's
  `extend()` (`src/stub_patches/drupal.rs`), and the closures Laravel's
  query builder hands a builder to (`src/stub_patches/laravel.rs`), are
  plain declarations. They are applied at parse time today, so the
  override has to give the same answer on every path that reads the
  class, including the file's own classes when the file is open.
- **phpstorm-stubs corrections.** The templates on the SPL iterator
  wrappers and the return types of `ReflectionClass`, `SimpleXMLElement`
  and the DOM classes. An override of a built-in has to reach
  `load_stub_class`'s callers too, which read the embedded class without
  going through `find_or_load_class`, and a phpstorm-stubs checkout under
  a stub path has to keep getting the same corrections.
- **Functions.** Most function patches are return types and templates.
  Overrides only cover classes; a function override replaces the
  declaration, so it has to repeat the parameter list or the overlay has
  to be extended to functions.

Move each one only where the stub reads as clearly as the Rust, and keep
the ones that dispatch on a signature scan or on call-site values.

---

## E8. The embedded stubs lack PHP 8.6 additions

**Impact: Low-Medium · Complexity: Low**

The pinned phpstorm-stubs commit has some of PHP 8.6 (`clamp()`,
`SortDirection`, `Io\Poll\Context`) but not all of it. Missing:

- `Time\Duration` and the rest of the `Time` namespace.
- `Uri\WhatWg\url_percent_encode()` and `Uri\WhatWg\UrlPercentEncodingMode`.
- The 8.6 deprecations: the alias functions (`is_integer()`, `is_long()`,
  `is_double()`, `doubleval()`), the `mb_ereg*` family, `spl_object_hash()`,
  `strcoll()` and a few more, and `ArrayIterator`'s sort and flag methods
  (`asort()`, `ksort()`, `getFlags()`, `setFlags()`, and the rest). Tusk
  PHP's `internal/checks/deprecated_functions.go` has the function list.

Add them to the `AJenbo/phpstorm-stubs` fork (or upstream) and bump
`stubs.lock`. Tusk PHP's `internal/stubs/php/core/*/php-8.6.php` lists
what 8.6's reflection reports. The cases are in
`tests/fixtures/tusk/php_8_6/`, marked `// ignore:`.


## E9. Measure what `ide.json` and `.phpstorm.meta.php` would add over the type engine

**Impact: Medium · Complexity: Low-Medium**

Two declarative formats tell an IDE what a package's strings and calls
mean. Laravel Idea's `ide.json` (schema `laravel-ide-v2.json`) lists
which arguments complete as route names, config keys, views and the like,
extra view paths, Blade directives and component namespaces, and code
generators. `.phpstorm.meta.php` gives `override()` return types per
argument value, `expectedArguments()` value lists, and `exitPoint()`s.
Phoxite reads both. We read neither, and that is fine as long as the
type engine already learns the same facts from the code itself.

This task is a measurement, not an implementation. Its answer is a short
list of what only these files can tell us, or the conclusion that nothing
is worth supporting.

**Rule.** A fact the format states that can also be gathered from real
code must lose to the type engine. Reading it from the file instead hides
an engine gap and goes stale when the code changes. Only facts that exist
nowhere in the code justify reading the file.

**Corpus.** Real files only, no hypothetical benefits:

- `projects/*` today: two `ide.json` (`spatie/laravel-data`,
  `spatie/laravel-permission`) and `.phpstorm.meta.php` in
  `nette/utils`, `nette/di`, `league/commonmark`, `nesbot/carbon`,
  `mockery/mockery`, `phpunit/phpunit`, the `yiisoft/*` packages (some as
  `.phpstorm.meta.php/` directories), and `jetbrains/phpstorm-stubs/meta`.
- A wider sample: the most installed Packagist packages that ship either
  file, so the result isn't decided by one project's dependencies.

**Method.** For each rule in each file, classify it as:

1. **Already served.** Our engine gives the same completion, type, or
   navigation from the code. Write down where it comes from.
2. **In the code, but we miss it.** File the gap in the domain document
   that owns it (type inference, Laravel, Blade) and fix it there.
3. **Only in the file.** Nothing in the code says it (for example a list
   of accepted string values that the code only checks at run time).

The first data point is `spatie/laravel-permission`'s `ide.json`: its
`blade.directives` (`@role`, `@hasrole`, …) repeat what the package's
service provider registers with `Blade::directive()`. That rule is class
1 or 2, never 3.

**Output.** A table per format with the counts per class and the rules in
class 3, the class 2 gaps filed, and a recommendation: support the class
3 subset of a format (and only that subset), or close the question.
Record the decision here, replacing this item.

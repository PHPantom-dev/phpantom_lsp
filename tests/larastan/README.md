# Larastan fixtures

The type and rule tests of [Larastan](https://github.com/larastan/larastan)
(3.16), ported to run in a project of their own. Larastan boots the
application its tests run in; PHPantom reads the same files statically.

- `data/` holds the `assertType()` fixtures of `tests/Type/data/`, run by
  `tests/assert_type_runner.rs`. Where upstream keeps a file per Laravel
  version, the one for Laravel 13.46 is ported.
- `app/`, `config/`, `database/` and `resources/` are upstream's
  `tests/application/`: the models, migrations, configuration, views and
  translations the fixtures read. The console commands under
  `app/Console/` carry assertions of their own and are a second runner
  root. `app/Providers/MacroServiceProvider.php` registers the macros
  upstream's `tests/bootstrap.php` registers before the tests run, the way
  an application registers them, and `bootstrap/providers.php` lists it.
- `data/config-file-resolution/` and `data/redis-predis/` are projects of
  their own, for the fixtures upstream runs with another configuration:
  extra config directories (a service provider merges them, as an
  application would) and the Predis Redis client.
- `rules/` holds the files the rule tests of `tests/Rules/` analyse. The
  tests themselves are the `.fixture` files in `tests/fixtures/larastan/`,
  run by `tests/fixture_runner.rs`.
- `stubs/` is the slice of Laravel 13.46 the fixtures touch: the classes
  `stub-classes.txt` lists, with their ancestors, copied with their
  declarations and docblocks and their function bodies emptied. Facades and
  the application keep their bodies, which PHPantom reads.

A gap is an assertion or expected error marked `// SKIP: reason`, the reason
describing what PHPantom does not do yet; each is filed in `docs/todo/`.

## Where the expectations differ from upstream

Larastan's types are not the reference. Each change below is commented at
the assertion, starting `Larastan says`:

- Out-of-scope refinements are written as their base types (`int<0, max>`
  as `int`, `non-empty-string` as `string`, and so on), `static(Foo)` as
  `Foo`, and assertions expecting `*ERROR*` or `*NEVER*` are dropped.
- A config value is its general type (`string`, not `'bar'`), since
  configuration can change at runtime. So is a value bound to a template
  from an array literal, as PHPStan does without bleeding edge.
- A closure with a declared return type returns that type, where Larastan
  reads the body.
- A few are corrections against what Laravel does at runtime: the public
  `email()` accessor on `App\User` runs and returns an `int`,
  `$builder->macro()` returns nothing, a macro returning a captured array
  or the first row of a `User` query returns that, and `str()` with no
  argument is the anonymous object Laravel declares.
- The rule fixtures expect PHPantom's own messages where it reports the
  same problem. Upstream's translation test also expects keys Laravel
  never reads (in a Blade comment, after a word, through methods Laravel 6
  removed); those are left out. `option('O')` and `option('v')` read an
  option by its shortcut, which Symfony rejects, so PHPantom reports them
  where upstream does not.

## Not ported

- `tests/Type/` cases for other Laravel versions, and the result-cache
  tests `config-file-dependency.php` and `config-file-scope-dependency.php`.
- Upstream's `database/schema/mysql-schema.dump`, which only its unit tests
  read.
- Rule tests for checks PHPantom has no counterpart for and does not plan
  one: Octane compatibility, `env()` outside config, unnecessary collection
  and `toArray()` calls, `value()` and `with()` without a closure, the auth
  facade and helper in request scope, `Model::make()`, public scopes and
  accessors, implicit query builder calls, `Config::collection()` on a
  non-array, deferrable providers without `provides()`, and the queue rules
  (`tests/Rules/Queue/`).

## Refreshing the stubs

```sh
mkdir -p target/scratch/larastan-stubs && cd target/scratch/larastan-stubs
# A composer.json requiring the packages composer.json lists, then:
composer install --no-scripts --no-plugins
cd -
rm -rf tests/larastan/stubs
php scripts/extract-framework-stubs.php --installed \
    target/scratch/larastan-stubs/vendor tests/larastan/stubs \
    tests/larastan/stub-classes.txt
```

# PHPStan PHPUnit and Mockery extension fixtures

The type and rule tests of [phpstan/phpstan-phpunit](https://github.com/phpstan/phpstan-phpunit)
and the tests of [phpstan/phpstan-mockery](https://github.com/phpstan/phpstan-mockery),
ported to run in a project of their own:

- `data/` holds the `assertType()` fixtures of `tests/Type/PHPUnit/`, laid
  out like upstream minus the `data/` segments, run by
  `tests/assert_type_runner.rs`.
- `rules/` holds the files the rule tests of `tests/Rules/` analyse, and
  under `rules/Type/` the ones the rule tests of `tests/Type/` analyse. The
  tests themselves are the `.fixture` files in
  `tests/fixtures/phpstan_phpunit/`, run by `tests/fixture_runner.rs`.
- `rules/Mockery/` holds the Mockery extension's tests and the classes they
  mock. Upstream has no rule tests: it analyses these files with PHPStan
  and expects no errors, so each one is a fixture that expects nothing.
- `stubs/` is the slice of PHPUnit 12 and Mockery the fixtures touch: the
  classes `stub-classes.txt` lists, with their ancestors, and PHPUnit's
  assertion functions, copied with their declarations and docblocks and
  their function bodies emptied. It is the project's vendor directory, and
  `composer.lock` records the PHPUnit version, which decides whether a data
  provider must be static.

A gap is an assertion or expected error marked `// SKIP: reason`, the reason
describing what PHPantom does not do yet. Where PHPantom has a check of its
own, the expected errors are PHPantom's messages on the lines it reports
them, and an error upstream does not report is a `// false_positive:` line.

Upstream runs several rule tests once per PHPUnit version. Each is ported
once, with the expectations for the version the project installs (PHPUnit
12.5) where upstream has them, and the fixture names the version otherwise.
The `fix()`
tests are not ported, since the fixture runner has no quick-fix mode; the
data files only they read are left out.

## Refreshing the stubs

```sh
mkdir -p target/scratch/stubs && cd target/scratch/stubs
# A composer.json requiring the packages composer.json lists, then:
composer install --no-scripts --no-plugins
cd -
rm -rf tests/phpstan_phpunit/stubs
php scripts/extract-framework-stubs.php --installed target/scratch/stubs/vendor \
    tests/phpstan_phpunit/stubs tests/phpstan_phpunit/stub-classes.txt
```

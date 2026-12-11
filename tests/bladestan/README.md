# Bladestan fixtures

The tests of [Bladestan](https://github.com/TomasVotruba/bladestan) (its
`rewrite` branch), the PHPStan extension for Blade templates, ported to run
in a project of their own. PHPantom reads the same template contract
Bladestan does, so its tests are a check on both halves of it: the variables
a template sees, from its signature, its component and its layouts, and the
errors reported against it.

- `app/` and `resources/` are Bladestan's `tests/skeleton/`, the application
  its tests run against. `app/Providers/TestServiceProvider.php` is its
  `tests/TestServiceProvider.php`, listed in `bootstrap/providers.php`.
- `rules/Fixture/` and `rules/Source/` are the files of `tests/Rules/` its
  rule tests analyse.
- `resources/views/signature/`, `merge/`, and the views beside them that
  the skeleton does not have, hold the templates that Bladestan's unit tests
  write inline, one view per case, named after the case. `merge/` pairs
  each `SignatureMergerTest` case with a layout. A line that reads a
  variable was added where a case had none to hover.
- `rules/Signature/contracts.php` renders each of those views with no data,
  so what a view's signature asks of its call sites is what is reported
  missing. That is how the signature a unit test inspects directly shows up
  in PHPantom.
- `stubs/` is the slice of Laravel 13 and Livewire 4 the project touches:
  the classes and helper files `stub-classes.txt` lists, with their
  ancestors, copied with their declarations and docblocks and their
  function bodies emptied.

The tests themselves are the `.fixture` files in `tests/fixtures/bladestan/`,
run by `tests/fixture_runner.rs`: diagnostics fixtures for the rule tests,
hover fixtures for the rest. Each says which upstream test it ports.

A case PHPantom does not answer yet is marked `// SKIP: reason`, and a
diagnostic PHPantom reports where Bladestan reports nothing is a
`// false_positive:` line. Each reason is filed in `docs/todo/blade.md` or
`docs/todo/bugs.md`. Where PHPantom reports the same problem in its own
words, or on a different line (the value rather than the call, the
declaration rather than the top of the template), the fixture expects
PHPantom's message and says so. A `$badge` method variable is expected as
the `InvokableComponentVariable` Laravel passes, where Bladestan declares a
`Closure`.

## Not ported

- Tests of the PHP Bladestan compiles a template to, which PHPantom has no
  counterpart of: `Blade/`, `Compiler/FileNameAndLineNumberAddingPreCompiler/`,
  `Compiler/PhpContentExtractor/`, `Compiler/BladeInertRegionMaskerTest`,
  `PhpParser/`, and the `CompileStandaloneTest` cases that check the
  compiled text of `@include`, `@includeFirst`, `@includeWhen`, `@use`,
  `<livewire:…>` tags and compile failures. The `SignatureExtractorTest`
  cases that strip a signature or `@extends`, or pick out the text a cache
  depends on, are compiler output too. `PropsDirectiveExtractorTest` is
  ported through the `@props` hover fixtures, which read every prop it
  splits out.
- Tests of Bladestan running inside PHPStan: `Bootstrap/`, `PHPStan/` (the
  result cache and its dependencies), `Laravel/`, `Console/` (generating
  signatures from render sites), and `Discovery/` (the files and view names
  it compiles).
- `ValueObject/TemplateSignatureTest`, a value object's own methods.
- The `ComponentScopeResolverTest` cases that name a view by a component
  namespace prefix (`skeleton::components.panel`, `rooted::pages.home`) no
  file of the project answers to, and `LivewireComponentClassResolverTest`'s
  unknown component, which asks Livewire for a name nothing renders.
- `tests/laravel-test.sh`, which runs Bladestan on a fresh Laravel
  application.

## Refreshing the stubs

```sh
mkdir -p target/scratch/stubs && cd target/scratch/stubs
# A composer.json requiring the packages composer.json lists, then:
composer install --no-scripts --no-plugins
cd -
rm -rf tests/bladestan/stubs
php scripts/extract-framework-stubs.php target/scratch/stubs/vendor \
    tests/bladestan/stubs tests/bladestan/stub-classes.txt
```

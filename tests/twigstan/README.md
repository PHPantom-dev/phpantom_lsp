# TwigStan fixtures

The end-to-end tests of [TwigStan](https://github.com/twigstan/twigstan),
the PHPStan-based Twig analyser, ported to run in a project of their own.
TwigStan types a template's variables from the renders that pass them, as
PHPantom does, so its tests are a check on the types PHPantom gives
template variables and on the errors it reports in templates.

- `EndToEnd/` holds the templates and PHP of TwigStan's
  `tests/EndToEnd/`, one directory per test, and `Fixtures/` the classes of
  its `tests/Fixtures/` the templates name. The test classes themselves
  are left out.
- `twig-loader.php` is TwigStan's `tests/twig-loader.php`, the environment
  its tests render with: its loader roots, the `app` global, and the
  extensions it registers.
- `EndToEnd/GetAttribute/RenderTemplates.php` renders the `*.render.twig`
  templates with the context upstream's `RenderTest::getContextForTemplates()`
  gives them. TwigStan reads that method through a context collector of
  its tests, which PHPantom has no counterpart of, so the renders are
  written out as calls PHPantom reads.
- `stubs/` is the project's vendor directory (`composer.json` sets
  `vendor-dir`): the slice of Twig 3 and Symfony 7.4 the project touches,
  the classes `stub-classes.txt` lists with their ancestors, copied with
  their declarations and docblocks and their function bodies emptied.
  The Twig extensions the environment registers are copied whole, so the
  filters and functions they declare are read, and
  `stubs/composer/installed.json` lists the packages, so they are indexed
  as installed packages rather than as the project's own code.

The tests themselves are the `.fixture` files in `tests/fixtures/twigstan/`,
run by `tests/fixture_runner.rs`. Each `{% assert_type %}` and
`{% print_assert_type %}` tag of a template is a hover assertion on the
expression it asserts, in a hover fixture named after the template. Each
test's expected errors (`errors.json`, and `errors.v3.json` for Twig 3) are
a diagnostics fixture named after the test, which also requires that no
template of the test names a template, filter, or function that does not
exist.

A case PHPantom does not answer yet is marked `// SKIP: reason`, and each
reason is filed in `docs/todo/lsp-features.md`. A variable TwigStan types
as `*ERROR*` does not exist where it is read, which PHPantom's hover says
as "Not passed by any render that was found". Where PHPantom spells the
same type differently (`?string` for `string|null`), the fixture expects
PHPantom's spelling and says so.

## Not ported

- `ErrorLocation/`, `ResultCache/`, and the `LevelMax` and
  `OnlyWithContext` tests other than the analysis of their templates: they
  test where TwigStan reports an error in its compiled PHP, its PHPStan
  result cache, its output for AI agents, and how it collects render
  points from configured paths.
- `RenderPoints/CustomControllerContextCollector.php` and
  `EndToEndContextCollector.php`, the context collectors TwigStan's tests
  configure. PHPantom finds the renders of a template by itself.
- The errors that are TwigStan's own: an `assert_type` a template fails on
  purpose (`NonIgnorableErrors/_assert_type.twig`), and a template its
  `@twigstan-abstract` comment marks as abstract being rendered
  (`AbstractTemplate/layout.twig`).
- Upstream's `tests/Baseline/`, `tests/Error/`, `tests/Finder/`,
  `tests/Processing/`, and `tests/Twig/`, which test TwigStan's compiler,
  its baseline, and how it finds templates. PHPantom reads templates as
  they are written, so it has no counterpart of them.

## Refreshing the stubs

```sh
mkdir -p target/scratch/stubs && cd target/scratch/stubs
# A composer.json requiring the packages composer.json lists, then:
composer install --no-scripts --no-plugins
cd -
rm -rf tests/twigstan/stubs
php scripts/extract-framework-stubs.php --installed target/scratch/stubs/vendor \
    tests/twigstan/stubs tests/twigstan/stub-classes.txt
```

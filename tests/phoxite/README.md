# Phoxite test cases

Test cases adapted from [Phoxite](https://github.com/samehelhawary/phoxite), a
PHP language server, licensed under the Apache License 2.0 (`LICENSE`, with
its `NOTICE`). Phoxite writes its tests as tables of PHP snippets with a
`/*|*/` caret and the expected answer. Only the cases that test something no
other PHPantom test covers are here; most of Phoxite's tables repeat what the
ported PHPStan, Psalm and framework-extension suites already check. A
behaviour found through Phoxite's tests but written up as a fresh test of our
own lives with the rest of our tests and is not listed here.

- `generic_collections.php`, `resolver_chains.php` and
  `untyped_properties.php` are `assertType()` fixtures run by
  `tests/assert_type_runner.rs`, taken from the type tables
  in Phoxite's `crates/phoxite/src/types/`. Each caret case became an
  `assertType()` call on the expression before the caret, with Phoxite's
  fixture classes in a namespace of their own.
- `type_cases.php` is the same kind of fixture, taken whole from Phoxite's
  `fixtures/php-types/` suite of one-file completion cases. It is kept as
  a smoke check even where other suites overlap, since each case is one
  short line.
- `refactor_refusals.rs` is part of the integration tests
  (`tests/integration/main.rs` includes it). It runs the selections
  Phoxite's `crates/phoxite/src/refactor/tests.rs` says the extract-variable,
  extract-method and inline-variable refactorings must refuse against our
  Extract variable, Extract function/method and Inline variable actions.

Each file names the Phoxite tests it was adapted from in its header.

Correct PHP behaviour is the reference, not Phoxite's answer. Where they
differ, the expectation is the correct one and a comment says why: Phoxite
widens literals for display (`string` where the value is `'x'`), keeps a
documented return type the native one rules out, and refuses some
refactorings only to be safe where ours keeps the behaviour. Cases that only
test Phoxite's own leniency or internals are left out. A gap in PHPantom is
marked `// SKIP: reason` in a fixture and is filed in `docs/todo/`.

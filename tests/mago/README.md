# Mago test cases

Test cases adapted from [Mago](https://github.com/carthage-software/mago), a
PHP toolchain written in Rust, licensed under MIT or Apache-2.0 at your option
(the MIT terms are in `LICENSE`). Mago's analyzer tests
(`crates/analyzer/tests/cases/`) are PHP files that must produce exactly the
issues their `@mago-expect` comments name; a few state a type outright with
`Mago\confirm()`. They have no `assertType()`, so each file here is a rewrite:
a `Mago\confirm()` became an `assertType()`, and so did a value Mago checks by
returning it from a function with a declared type or by passing it to a typed
parameter.

The files are `assertType()` fixtures run by `tests/assert_type_runner.rs`.
Each names the Mago case it was adapted from in its header, and puts its
classes in a namespace of its own. Only cases that test something no other
PHPantom test covers are here. Mago cases ported earlier as hand-written
tests live with the rest of our integration tests and are not listed here.

Correct PHP behaviour is the reference, not Mago's answer. Where PHPantom
is more precise, the expectation is PHPantom's and a comment gives Mago's.
Cases that only refine `string` or `int` are left out. A gap in PHPantom is
marked `// SKIP cause` in a fixture and is filed in `docs/todo/`.

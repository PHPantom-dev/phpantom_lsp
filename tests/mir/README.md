# mir test cases

Test cases ported from [mir](https://github.com/jorgsowa/mir), the PHP
analyser behind php-lsp, written in Rust and licensed under MIT (the terms
are in `LICENSE`). mir's analyser tests
(`crates/mir-analyzer/tests/fixtures/`) are `.phpt` files: a description,
one or more PHP sections, and the issues the code must produce. A
`/** @mir-check $x is T */` docblock above a statement states the type `$x`
has there.

Each file here is one of those cases rewritten as an `assertType()` fixture
run by `tests/assert_type_runner.rs`: every `@mir-check` became an
`assertType()` before its statement, and the expected issues and the
configuration section were dropped. The header names the case it came from
and repeats its description. A case's classes go in a namespace of its own,
except where the case names its own classes in strings, and a case written
as several files is joined into one, with a comment where each file began.
The directories follow mir's: `flow/` is mir's `flow/`, and the rest come
from `by-kind/`.

Correct PHP behaviour is the reference, not mir's answer. mir accepts a
check after widening literals and integer ranges to their base type, so
many of its expectations are wider than the type PHPantom gives; where
PHPantom's type is the correct one, the expectation is ours and a comment
gives mir's. Checks that only refine `string` or `int` were left out, and
so were the cases in which mir tests that a wrong check is reported. A gap
in PHPantom is marked `// SKIP cause` in a fixture and is filed in
`docs/todo/`.

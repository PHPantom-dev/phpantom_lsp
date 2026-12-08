# Pun test cases

Test fixtures adapted from [Pun](https://github.com/shipfastlabs/pun), a PHP
formatter, linter and analyser, licensed under the MIT License (`LICENSE`).
Pun checks its analyser against PHPStan: each directory under
`crates/pun-analyse/tests/fixtures/` holds PHP written for the test and the
errors PHPStan reports on it, among them the answers to its
`\PHPStan\dumpType()` calls. Here each answered `dumpType()` call became an
`assertType()` call expecting PHPStan's answer, run by
`tests/assert_type_runner.rs`. The directories mirror Pun's, and each file
names the fixture it came from in its header.

Only the files where PHPantom agrees with most of PHPStan's answers are here.
Dropped from them are the lines where the two differ only in a refinement
PHPantom does not track: string refinements like `non-empty-string`, integer
ranges, `non-empty-array`, `true`/`false` against `bool`, and subtracted types
like `mixed~null`. So are a few answers only PHPStan's notation can write: the
`*ERROR*` type, and a template named with the function whose argument it is.

Correct PHP behaviour is the reference, not PHPStan's answer. Where they
differ and PHPantom is right, the expectation is PHPantom's and a comment says
what PHPStan says and why: PHPStan allows for 32-bit builds, keeps behaviour
older PHP versions had, and widens some values PHPantom knows exactly. Where
both are wrong, the expectation is the correct answer. A gap in PHPantom is
marked `// SKIP: reason`, the reason saying what PHPantom does not do yet.

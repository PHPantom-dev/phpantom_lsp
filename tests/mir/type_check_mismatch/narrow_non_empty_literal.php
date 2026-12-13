<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/narrow_non_empty_literal.phpt. See README.md.
//
// Narrowing non-empty-string with === 'literal' should yield 'literal' in
// true branch.

namespace MirNarrowNonEmptyLiteral;

use function PHPStan\Testing\assertType;

/** @param non-empty-string $x */
function test_non_empty_literal_narrow(string $x): void {
    if ($x === 'foo') {
        assertType("'foo'", $x);
        $_ = $x;
    }
}

/** @param numeric-string $x */
function test_numeric_literal_narrow(string $x): void {
    if ($x === '42') {
        assertType("'42'", $x);
        $_ = $x;
    }
}

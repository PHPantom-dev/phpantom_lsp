<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_numeric_excludes_nan_infinity_literals.phpt. See README.md.
//
// is_numeric() true-branch excludes the 'NAN' literal from a 'NAN'|'42'
// union — 'NAN' is not a PHP numeric string, unlike '42'. False-branch keeps
// it.

namespace MirIsNumericExcludesNanInfinityLiterals;

use function PHPStan\Testing\assertType;

/** @param 'NAN'|'42' $s */
function test_true_branch(string $s): void {
    if (is_numeric($s)) {
        assertType("'42'", $s);
        $_ = $s;
    }
}
/** @param 'NAN'|'42' $s */
function test_false_branch(string $s): void {
    if (!is_numeric($s)) {
        assertType("'NAN'", $s);
        $_ = $s;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_bool_comparison_narrows_truthy.phpt. See README.md.
//
// `$x == true`/`$x == false` (and negated/swapped forms) narrow like a bare
// truthy/falsy check, since PHP defines loose comparison to a bool literal
// as `(bool)$x === value`.

namespace MirLooseBoolComparisonNarrowsTruthy;

use function PHPStan\Testing\assertType;

/** @param string $x */
function test_equal_true(string $x): void {
    if ($x == true) {
        assertType('non-falsy-string', $x);
        $_ = $x;
    } else {
        assertType("''|'0'", $x);
        $_ = $x;
    }
}

/** @param string $x */
function test_equal_false(string $x): void {
    if ($x == false) {
        assertType("''|'0'", $x);
        $_ = $x;
    } else {
        assertType('non-falsy-string', $x);
        $_ = $x;
    }
}

/** @param string $x */
function test_not_equal_true(string $x): void {
    if ($x != true) {
        assertType("''|'0'", $x);
        $_ = $x;
    }
}

/** @param string $x */
function test_not_equal_false(string $x): void {
    if ($x != false) {
        assertType('non-falsy-string', $x);
        $_ = $x;
    }
}

/** @param string $x */
function test_swapped_operands(string $x): void {
    if (true == $x) {
        assertType('non-falsy-string', $x);
        $_ = $x;
    }
}

function test_non_bool_equal_not_narrowed(int $x): void {
    if ($x == 1) {
        assertType('1', $x); // mir says `int`.
        $_ = $x;
    }
}

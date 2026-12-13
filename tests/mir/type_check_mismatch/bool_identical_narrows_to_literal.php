<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/bool_identical_narrows_to_literal.phpt. See README.md.
//
// === true/false on a `bool` narrows to the specific literal, not the wide
// bool type. `$x: bool; if ($x === false)` true-branch → `false`; `$x !==
// false` true-branch → `true`.

namespace MirBoolIdenticalNarrowsToLiteral;

use function PHPStan\Testing\assertType;

/** @param bool $x */
function test_eq_false(bool $x): void {
    if ($x === false) {
        assertType('false', $x);
        $_ = $x;
    } else {
        assertType('true', $x);
        $_ = $x;
    }
}

/** @param bool $x */
function test_neq_false(bool $x): void {
    if ($x !== false) {
        assertType('true', $x);
        $_ = $x;
    } else {
        assertType('false', $x);
        $_ = $x;
    }
}

/** @param bool $x */
function test_eq_true(bool $x): void {
    if ($x === true) {
        assertType('true', $x);
        $_ = $x;
    } else {
        assertType('false', $x);
        $_ = $x;
    }
}

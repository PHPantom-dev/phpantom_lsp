<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/int_comparison_n_dependent_null_stripping.phpt. See README.md.
//
// `$x >= N` / `$x < N` strip null on a nullable receiver only when N makes
// it possible — PHP compares null to an int by converting null to
// bool(false) and the literal to bool(N), so whether null survives depends
// on whether N == 0, unlike the already-fixed N-independent `>`/`<=`
// directions. Covers both var and property receivers.

namespace MirIntComparisonNDependentNullStripping;

use function PHPStan\Testing\assertType;

function greaterOrEqualZeroAdmitsNull(?int $x): void {
    if ($x >= 0) {
        assertType('int<0, max>|null', $x);
        $_ = 1;
    }
}

function greaterOrEqualNonzeroExcludesNull(?int $x): void {
    if ($x >= 5) {
        assertType('int<5, max>', $x);
        $_ = 1;
    }
}

function lessZeroExcludesNull(?int $x): void {
    if ($x < 0) {
        assertType('int<min, -1>', $x);
        $_ = 1;
    }
}

function lessNonzeroAdmitsNull(?int $x): void {
    if ($x < 5) {
        assertType('int<min, 4>|null', $x);
        $_ = 1;
    }
}

class Box {
    public ?int $n = null;
}

function propGreaterOrEqualNonzeroExcludesNull(Box $x): void {
    if ($x->n >= 5) {
        assertType('int<5, max>', $x->n);
        $_ = 1;
    }
}

function propLessZeroExcludesNull(Box $x): void {
    if ($x->n < 0) {
        assertType('int<min, -1>', $x->n);
        $_ = 1;
    }
}

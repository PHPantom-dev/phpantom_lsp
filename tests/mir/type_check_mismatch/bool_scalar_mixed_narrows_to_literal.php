<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/bool_scalar_mixed_narrows_to_literal.phpt. See README.md.
//
// `$x === true`/`false` on `scalar`/`mixed` narrows to the specific bool
// literal on a match (mirrors literal_comparison_collapses_wide_atoms.phpt's
// string/int treatment) instead of dropping the atom (scalar, unsound —
// could produce an empty type) or keeping it unnarrowed (mixed, imprecise).
// The non-match branch must keep the wide type unchanged.

namespace MirBoolScalarMixedNarrowsToLiteral;

use function PHPStan\Testing\assertType;

/** @param scalar $x */
function scalarEqTrue($x): void {
    if ($x === true) {
        assertType('true', $x);
        $_ = $x;
    } else {
        assertType('scalar', $x);
        $_ = $x;
    }
}

/** @param scalar $x */
function scalarEqFalse($x): void {
    if ($x === false) {
        assertType('false', $x);
        $_ = $x;
    } else {
        assertType('scalar', $x);
        $_ = $x;
    }
}

function mixedEqTrue(mixed $x): void {
    if ($x === true) {
        assertType('true', $x);
        $_ = $x;
    } else {
        assertType('mixed', $x);
        $_ = $x;
    }
}

function mixedNeqFalse(mixed $x): void {
    if ($x !== false) {
        // mir: mixed. The check rules `false` out of it.
        assertType('mixed~false', $x);
        $_ = $x;
    } else {
        assertType('false', $x);
        $_ = $x;
    }
}

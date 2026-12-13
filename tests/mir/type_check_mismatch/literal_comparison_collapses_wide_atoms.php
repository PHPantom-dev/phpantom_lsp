<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/literal_comparison_collapses_wide_atoms.phpt. See README.md.
//
// `$x === 'foo'`/`$x === 5` collapses a wide `string|int|mixed`/`scalar`/
// `mixed` atom to the exact literal, not just the narrower named subtypes
// (TNonEmptyString, TIntRange, ...) — every atom in the union can be proven
// to be exactly that literal, the same reasoning the narrower siblings
// already use.

namespace MirLiteralComparisonCollapsesWideAtoms;

use function PHPStan\Testing\assertType;

function narrowsWideStringToLiteral(string $x): void {
    if ($x === 'foo') {
        assertType("'foo'", $x);
        $_ = $x;
    }
}

/** @param scalar $x */
function narrowsScalarToStringLiteral($x): void {
    if ($x === 'foo') {
        assertType("'foo'", $x);
        $_ = $x;
    }
}

function narrowsMixedToStringLiteral(mixed $x): void {
    if ($x === 'foo') {
        assertType("'foo'", $x);
        $_ = $x;
    }
}

function narrowsWideIntToLiteral(int $x): void {
    if ($x === 5) {
        assertType('5', $x);
        $_ = $x;
    }
}

/** @param scalar $x */
function narrowsScalarToIntLiteral($x): void {
    if ($x === 5) {
        assertType('5', $x);
        $_ = $x;
    }
}

function narrowsMixedToIntLiteral(mixed $x): void {
    if ($x === 5) {
        assertType('5', $x);
        $_ = $x;
    }
}

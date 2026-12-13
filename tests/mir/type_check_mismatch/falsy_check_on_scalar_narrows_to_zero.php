<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/falsy_check_on_scalar_narrows_to_zero.phpt. See README.md.
//
// Falsy check on int narrows to 0; falsy check on float narrows to 0
// (literal float 0.0 displays as "0").

namespace MirFalsyCheckOnScalarNarrowsToZero;

use function PHPStan\Testing\assertType;

/** @param int $x */
function test_int(int $x): void {
    if (!$x) {
        assertType('0', $x);
        $_ = $x;
    }
}

/** @param float $f */
function test_float(float $f): void {
    if (!$f) {
        assertType('0.0', $f); // mir says `0`.
        $_ = $f;
    }
}

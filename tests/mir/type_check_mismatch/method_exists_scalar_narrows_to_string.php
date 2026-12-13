<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/method_exists_scalar_narrows_to_string.phpt. See README.md.
//
// method_exists()/property_exists() true branch narrows a
// `bool|int|float|string` argument to `string`, not `object` — a scalar can
// never be an object instance.

namespace MirMethodExistsScalarNarrowsToString;

use function PHPStan\Testing\assertType;

/** @param scalar $x */
function test_method_exists_scalar_narrows_to_string($x): void {
    if (method_exists($x, 'bar')) {
        assertType('string', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `scalar`)
        $_ = $x;
    }
}

/** @param scalar $x */
function test_property_exists_scalar_narrows_to_string($x): void {
    if (property_exists($x, 'prop')) {
        assertType('string', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `scalar`)
        $_ = $x;
    }
}

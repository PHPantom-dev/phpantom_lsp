<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/non_byref_param_out_ignored.phpt. See README.md.
//
// @param-out on a non-by-reference parameter has no effect — the variable
// type after the call should remain unchanged. (Declare the param &$val to
// see it work.)

namespace MirNonByrefParamOutIgnored;

use function PHPStan\Testing\assertType;

/**
 * @param-out string $val
 */
function noEffect(mixed $val): void {
    // not by-ref: $val is a copy
}

$x = 42;
noEffect($x);
assertType('42', $x); // mir says `int`.
$_ = $x;

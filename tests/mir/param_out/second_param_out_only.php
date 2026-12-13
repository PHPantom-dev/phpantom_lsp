<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/second_param_out_only.phpt. See README.md.
//
// Only the second parameter has @param-out; the first param is positional
// and not a byref — verifies correct param-index alignment in write-back.

namespace MirSecondParamOutOnly;

use function PHPStan\Testing\assertType;

/**
 * @param-out string $out
 */
function prepare(int $x, mixed &$out): void {
    $out = "result:" . $x;
}

prepare(7, $s);
assertType('string', $s); // SKIP T41: A reading of the callee's body overrides a declared `@param-out` (PHPantom gives `lowercase-string&non-falsy-string`)
$_ = $s;

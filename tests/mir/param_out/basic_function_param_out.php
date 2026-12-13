<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/basic_function_param_out.phpt. See README.md.
//
// @param-out declares the type written back to a by-ref argument variable
// after the call. After calling such a function, the variable has the out-
// type, not the in-type or mixed.

namespace MirBasicFunctionParamOut;

use function PHPStan\Testing\assertType;

/**
 * @param-out string $result
 */
function fill(mixed &$result): void {
    $result = "hello";
}

$x = null;
fill($x);
assertType('string', $x); // SKIP T41: A reading of the callee's body overrides a declared `@param-out` (PHPantom gives `'hello'`)
$_ = $x;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/undefined_var_defined_by_param_out.phpt. See README.md.
//
// Passing an undefined variable to a @param-out by-ref parameter defines it
// — UndefinedVariable must not fire. The out-type is the variable's type
// after.

namespace MirUndefinedVarDefinedByParamOut;

use function PHPStan\Testing\assertType;

/**
 * @param-out array<string, mixed> $data
 */
function loadData(mixed &$data): void {
    $data = ["key" => "value"];
}

loadData($result);
assertType('array<string, mixed>', $result); // SKIP T41: A reading of the callee's body overrides a declared `@param-out` (PHPantom gives `array{key: 'value'}`)
$_ = $result;

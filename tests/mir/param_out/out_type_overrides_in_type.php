<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/out_type_overrides_in_type.phpt. See README.md.
//
// When both @param (in-type) and @param-out (out-type) are declared, the
// out-type takes effect for the variable after the call. The in-type is
// unaffected.

namespace MirOutTypeOverridesInType;

use function PHPStan\Testing\assertType;

/**
 * @param mixed $value
 * @param-out string $value
 */
function stringify(mixed &$value): void {
    $value = (string) $value;
}

$v = 42;
stringify($v);
assertType('string', $v);
$_ = $v;

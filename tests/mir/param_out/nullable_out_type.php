<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/nullable_out_type.phpt. See README.md.
//
// @param-out with a nullable type: after the call the variable is nullable.

namespace MirNullableOutType;

use function PHPStan\Testing\assertType;

/**
 * @param-out int|null $found
 */
function findFirst(array $haystack, mixed &$found): bool {
    $found = $haystack[0] ?? null;
    return $found !== null;
}

findFirst([1, 2], $val);
assertType('int|null', $val);
$_ = $val;

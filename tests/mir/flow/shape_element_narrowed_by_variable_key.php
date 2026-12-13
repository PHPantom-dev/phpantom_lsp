<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/shape_element_narrowed_by_variable_key.phpt. See README.md.
//
// A check on `$s[$k]` narrows the element of a closed shape read through
// that key.

namespace MirShapeElementNarrowedByVariableKey;

use function PHPStan\Testing\assertType;

/** @param array{a: int|string, b: string|null} $s */
function f(array $s, string $k): void {
    if (is_string($s[$k])) {
        $z = $s[$k];
        assertType('string', $z);
        echo $z;
    }
}

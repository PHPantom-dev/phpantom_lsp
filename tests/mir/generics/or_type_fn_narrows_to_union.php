<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/or_type_fn_narrows_to_union.phpt. See README.md.
//
// `is_int($x) || is_string($x)` in an if-condition's true branch must narrow
// $x to int|string — the scalar-type-check counterpart of instanceof-OR
// narrowing, which only recognized `instanceof` conditions.

namespace MirOrTypeFnNarrowsToUnion;

use function PHPStan\Testing\assertType;

/**
 * @param int|string|bool $x
 */
function bar($x): void {
    if (is_int($x) || is_string($x)) {
        assertType('int|string', $x);
        $_ = 1;
    }
}

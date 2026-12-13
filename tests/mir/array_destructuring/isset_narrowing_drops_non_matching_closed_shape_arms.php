<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/isset_narrowing_drops_non_matching_closed_shape_arms.phpt. See README.md.
//
// `isset($arr['a'])` on a union of closed shapes must exclude the arms that
// lack the key entirely, not just narrow the arm that has it — otherwise a
// later access still sees the no-key arm and gets flagged as non-existent.

namespace MirIssetNarrowingDropsNonMatchingClosedShapeArms;

use function PHPStan\Testing\assertType;

/**
 * @param array{type: string, a: int}|array{type: string, b: string} $arr
 */
function test(array $arr): void {
    if (isset($arr['a'])) {
        $val = $arr['a'];
        assertType('int', $val);
        echo 1;
    }
}

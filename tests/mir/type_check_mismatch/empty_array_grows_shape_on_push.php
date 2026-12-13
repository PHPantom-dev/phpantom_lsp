<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/empty_array_grows_shape_on_push.phpt. See README.md.
//
// A single `[]` push onto a proven-empty `list<T>` (straight-line code, not
// a loop) grows the closed `array{}` shape by one property instead of
// collapsing straight to `list<int>` — the same shape-preserving precision
// an array literal `[1]` itself would type as.

namespace MirEmptyArrayGrowsShapeOnPush;

use function PHPStan\Testing\assertType;

/** @param list<int> $arr */
function test(array $arr): void {
    if ($arr === []) {
        $arr[] = 1;
        assertType('array{0: 1}', $arr);
        $_ = $arr;
    }
}

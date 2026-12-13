<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/empty_array_grows_shape_on_sequential_pushes.phpt. See README.md.
//
// Several sequential `[]` pushes in straight-line code keep growing the same
// list shape, one property per push, staying list-shaped throughout.

namespace MirEmptyArrayGrowsShapeOnSequentialPushes;

use function PHPStan\Testing\assertType;

/** @param list<int> $arr */
function test(array $arr): void {
    if ($arr === []) {
        $arr[] = 1;
        $arr[] = 2;
        $arr[] = 3;
        assertType('array{0: 1, 1: 2, 2: 3}', $arr);
        $_ = $arr;
    }
}

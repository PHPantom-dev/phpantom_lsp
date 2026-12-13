<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/shape_growth_overwrite_then_grow_again.phpt. See README.md.
//
// Growing a shape with a new key and overwriting an already-known key
// compose correctly: overwriting 'a' twice must not add a duplicate
// property, and a later new key ('b') still grows the shape rather than
// generalizing it.

namespace MirShapeGrowthOverwriteThenGrowAgain;

use function PHPStan\Testing\assertType;

/** @param array<string, int> $counts */
function test(array $counts): void {
    if ($counts === []) {
        $counts['a'] = 1;
        $counts['a'] = 2;
        $counts['b'] = 3;
        assertType('array{a: 2, b: 3}', $counts);
        $_ = $counts;
    }
}

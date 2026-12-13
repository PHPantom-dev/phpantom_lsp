<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/empty_array_grows_assoc_shape_on_keyed_write.phpt. See README.md.
//
// A keyed write (`$counts['total'] = …`) onto a proven-empty plain
// `array<string, int>` grows the closed shape by that one key, the same way
// push notation grows a list shape.

namespace MirEmptyArrayGrowsAssocShapeOnKeyedWrite;

use function PHPStan\Testing\assertType;

/** @param array<string, int> $counts */
function test(array $counts): void {
    if ($counts === []) {
        $counts['total'] = 5;
        assertType('array{total: 5}', $counts);
        $_ = $counts;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_truthy_narrows_to_non_empty.phpt. See README.md.
//
// Truthy check on array<K,V> narrows to non-empty-array<K,V>; likewise for
// list.

namespace MirArrayTruthyNarrowsToNonEmpty;

use function PHPStan\Testing\assertType;

/** @param array<string> $items */
function test_array(array $items): void {
    if ($items) {
        assertType('non-empty-array<int|string, string>', $items);
        $_ = $items;
    } else {
        assertType('array{}', $items); // mir says `array<int|string, string>`.
        $_ = $items;
    }
}

/** @param list<int> $nums */
function test_list(array $nums): void {
    if ($nums) {
        assertType('non-empty-list<int>', $nums);
        $_ = $nums;
    } else {
        assertType('array{}', $nums); // mir says `list<int>`.
        $_ = $nums;
    }
}

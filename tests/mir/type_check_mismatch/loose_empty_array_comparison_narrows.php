<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_empty_array_comparison_narrows.phpt. See README.md.
//
// $arr == [] / != [] narrow array emptiness just like the strict === []/ !==
// [] case — loose array equality requires identical key/value pairs, so it's
// exactly as sound.

namespace MirLooseEmptyArrayComparisonNarrows;

use function PHPStan\Testing\assertType;

/** @param list<int> $arr */
function test_not_equal_narrows(array $arr): void {
    if ($arr != []) {
        assertType('non-empty-list<int>', $arr);
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_equal_else_narrows(array $arr): void {
    if ($arr == []) {
        // empty branch — no check needed
    } else {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_equal_narrows(array $arr): void {
    if ($arr == []) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

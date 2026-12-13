<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_is_list_narrows.phpt. See README.md.
//
// array_is_list() narrows the argument to a list type in the true branch.

namespace MirArrayIsListNarrows;

use function PHPStan\Testing\assertType;

/** @param array<int, string> $arr */
function test_int_keyed(array $arr): void {
    if (array_is_list($arr)) {
        assertType('list<string>', $arr);
        $_ = $arr;
    }
}

/** @param non-empty-array<int, string> $arr */
function test_non_empty_int_keyed(array $arr): void {
    if (array_is_list($arr)) {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

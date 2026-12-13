<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_first_last_narrows_non_empty.phpt. See README.md.
//
// array_key_first($arr)/array_key_last($arr) !== null narrows $arr to non-
// empty-array, same non-empty idiom as count($arr) > 0.

namespace MirArrayKeyFirstLastNarrowsNonEmpty;

use function PHPStan\Testing\assertType;

/** @param array<string, int> $arr */
function test_key_first_not_null(array $arr): void {
    if (array_key_first($arr) !== null) {
        assertType('non-empty-array<string, int>', $arr);
        $_ = $arr;
    }
}

/** @param array<string, int> $arr */
function test_key_last_not_null_reversed(array $arr): void {
    if (null !== array_key_last($arr)) {
        assertType('non-empty-array<string, int>', $arr);
        $_ = $arr;
    }
}

/** @param array<string, int> $arr */
function test_key_first_null_narrows_to_empty_shape(array $arr): void {
    if (array_key_first($arr) === null) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

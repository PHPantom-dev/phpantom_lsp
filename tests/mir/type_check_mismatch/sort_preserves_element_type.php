<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/sort_preserves_element_type.phpt. See README.md.
//
// In-place sort functions preserve element types; re-indexing sorts
// (sort/rsort/usort/shuffle) convert to list; key-preserving sorts
// (asort/arsort/ksort/krsort/uasort/uksort/natsort/natcasesort) keep the
// original type.

namespace MirSortPreservesElementType;

use function PHPStan\Testing\assertType;

/** @param list<int> $arr */
function test_sort_list(array $arr): void {
    sort($arr);
    assertType('list<int>', $arr);
    $_ = $arr;
}

/** @param non-empty-list<string> $arr */
function test_rsort_non_empty_list(array $arr): void {
    rsort($arr);
    assertType('non-empty-list<string>', $arr);
    $_ = $arr;
}

/** @param list<int> $arr */
function test_usort_list(array $arr): void {
    usort($arr, fn($a, $b) => $a - $b);
    assertType('list<int>', $arr);
    $_ = $arr;
}

/** @param list<string> $arr */
function test_asort_preserves_type(array $arr): void {
    asort($arr);
    assertType('array<int<0, max>, string>', $arr); // mir says `list<string>`; these keep the keys, so a list stops being one.
    $_ = $arr;
}

/** @param non-empty-list<float> $arr */
function test_ksort_non_empty(array $arr): void {
    ksort($arr);
    assertType('non-empty-array<int<0, max>, float>', $arr); // mir says `non-empty-list<float>`; these keep the keys, so a list stops being one.
    $_ = $arr;
}

/** @param list<string> $arr */
function test_natsort_preserves_type(array $arr): void {
    natsort($arr);
    assertType('array<int<0, max>, string>', $arr); // mir says `list<string>`; these keep the keys, so a list stops being one.
    $_ = $arr;
}

/** @param non-empty-list<string> $arr */
function test_natcasesort_preserves_type(array $arr): void {
    natcasesort($arr);
    assertType('non-empty-array<int<0, max>, string>', $arr); // mir says `non-empty-list<string>`; these keep the keys, so a list stops being one.
    $_ = $arr;
}

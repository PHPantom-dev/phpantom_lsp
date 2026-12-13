<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_slice_preserves_element_type.phpt. See README.md.
//
// array_slice preserves element type; list source without preserve_keys
// returns list.

namespace MirArraySlicePreservesElementType;

use function PHPStan\Testing\assertType;

/** @param list<string> $items */
function test_list_slice(array $items): void {
    $r = array_slice($items, 1);
    assertType('list<string>', $r);
    $_ = $r;
}

/** @param list<string> $items */
function test_list_slice_with_length(array $items): void {
    $r = array_slice($items, 0, 3);
    assertType('list<string>', $r);
    $_ = $r;
}

/** @param array<string, int> $map */
function test_assoc_slice(array $map): void {
    $r = array_slice($map, 1);
    assertType('array<string, int>', $r);
    $_ = $r;
}

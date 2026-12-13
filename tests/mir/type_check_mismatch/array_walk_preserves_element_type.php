<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_walk_preserves_element_type.phpt. See README.md.
//
// array_walk()/array_walk_recursive() mutate values in place without adding,
// removing, or reordering keys — the by-ref array keeps its original type
// instead of collapsing to the stub's declared object|array.

namespace MirArrayWalkPreservesElementType;

use function PHPStan\Testing\assertType;

/** @param list<int> $arr */
function test_array_walk_preserves_list(array $arr): void {
    array_walk($arr, function ($v) {
        echo $v;
    });
    assertType('list<int>', $arr);
    $_ = $arr;
}

/** @param non-empty-array<string, int> $arr */
function test_array_walk_recursive_preserves_type(array $arr): void {
    array_walk_recursive($arr, function ($v) {
        echo $v;
    });
    assertType('non-empty-array<string, int>', $arr);
    $_ = $arr;
}

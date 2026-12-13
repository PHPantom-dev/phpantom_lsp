<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_push_unshift_updates_type.phpt. See README.md.
//
// array_push and array_unshift update the by-ref array to a non-empty type
// with the pushed element types merged in.

namespace MirArrayPushUnshiftUpdatesType;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_push_same_type(array $arr, string $val): void {
    array_push($arr, $val);
    assertType('non-empty-list<string>', $arr);
    $_ = $arr;
}

/** @param list<string> $arr */
function test_push_widens_value_type(array $arr, int $extra): void {
    array_push($arr, $extra);
    assertType('non-empty-list<string|int>', $arr);
    $_ = $arr;
}

/** @param list<string> $arr */
function test_unshift_same_type(array $arr, string $val): void {
    array_unshift($arr, $val);
    assertType('non-empty-list<string>', $arr);
    $_ = $arr;
}

/** @param non-empty-list<int> $arr */
function test_push_already_non_empty(array $arr, int $val): void {
    array_push($arr, $val);
    assertType('non-empty-list<int>', $arr);
    $_ = $arr;
}

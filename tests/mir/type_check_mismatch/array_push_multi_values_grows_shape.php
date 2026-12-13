<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_push_multi_values_grows_shape.phpt. See README.md.
//
// `array_push($arr, ...$values)` with several arguments in one call pushes
// each value in order, same as that many sequential `$arr[] = …;` writes —
// the resulting shape gains one property per pushed value.

namespace MirArrayPushMultiValuesGrowsShape;

use function PHPStan\Testing\assertType;

function test(): void {
    $arr = [];
    array_push($arr, 1, 2, 3);
    assertType('array{0: 1, 1: 2, 2: 3}', $arr);
    $_ = $arr;
}

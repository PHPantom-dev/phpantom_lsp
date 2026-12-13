<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_over_array_literal_preserves_list.phpt. See README.md.
//
// FN: a literal array (`[1, 2, 3]`) is represented as `TKeyedArray{is_list:
// true}`, not `TList`/`TNonEmptyList` — array_map's list/non-empty detection
// only matched the latter two, so mapping over a literal list lost list-ness
// and fell back to a generic `array<int, T>`.

namespace MirArrayMapOverArrayLiteralPreservesList;

use function PHPStan\Testing\assertType;

$arr = [1, 2, 3];
$mapped = array_map(function (int $x) {
    return $x * 2;
}, $arr);
assertType('array{2, 4, 6}', $mapped); // mir says `array{0: int, 1: int, 2: int}`.
$_ = $mapped;

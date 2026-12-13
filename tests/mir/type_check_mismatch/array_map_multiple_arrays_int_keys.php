<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_multiple_arrays_int_keys.phpt. See README.md.
//
// array_map over multiple arrays re-indexes with integer keys

namespace MirArrayMapMultipleArraysIntKeys;

use function PHPStan\Testing\assertType;

/**
 * @param array<string, int> $a
 * @param array<string, int> $b
 */
function test(array $a, array $b): void {
    $r = array_map(fn(int $x, int $y): int => $x + $y, $a, $b);
    assertType('list<int>', $r); // mir says `array<int, int>`.
    $_ = $r;
}

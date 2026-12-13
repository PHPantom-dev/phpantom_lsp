<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/range_int_bounds.phpt. See README.md.
//
// range() with integer literal bounds returns non-empty-list<int<min,max>>.

namespace MirRangeIntBounds;

use function PHPStan\Testing\assertType;

function test_ascending(): void {
    $r = range(1, 5);
    assertType('array{1, 2, 3, 4, 5}', $r); // mir says `non-empty-list<int<1, 5>>`.
    $_ = $r;
}

function test_descending(): void {
    $r = range(5, 1);
    assertType('array{5, 4, 3, 2, 1}', $r); // mir says `non-empty-list<int<1, 5>>`.
    $_ = $r;
}

function test_single_point(): void {
    $r = range(3, 3);
    assertType('array{3}', $r); // mir says `non-empty-list<int<3, 3>>`.
    $_ = $r;
}

function test_zero_based(): void {
    $r = range(0, 9);
    assertType('array{0, 1, 2, 3, 4, 5, 6, 7, 8, 9}', $r); // mir says `non-empty-list<int<0, 9>>`.
    $_ = $r;
}

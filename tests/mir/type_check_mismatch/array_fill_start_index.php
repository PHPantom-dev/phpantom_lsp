<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_fill_start_index.phpt. See README.md.
//
// `array_fill_return_type` never read `$start_index` (1st arg) — a nonzero
// start (or a negative one, where only the first key keeps it and the rest
// restart from 0) was still typed as `non-empty-list`, even though PHP only
// produces a list when `$start_index` is exactly 0.

namespace MirArrayFillStartIndex;

use function PHPStan\Testing\assertType;

function fillFromZeroIsList(): void {
    $r = array_fill(0, 3, 'x');
    assertType("array{'x', 'x', 'x'}", $r); // mir says `non-empty-list<"x">`.
    $_ = $r;
}

function fillFromPositiveStartIsNotList(): void {
    $r = array_fill(5, 3, 'x');
    assertType("array{5: 'x', 6: 'x', 7: 'x'}", $r); // mir says `non-empty-array<int, "x">`.
    $_ = $r;
}

function fillFromNegativeStartIsNotList(): void {
    $r = array_fill(-2, 3, 'x');
    assertType("array{-2: 'x', -1: 'x', 0: 'x'}", $r); // mir says `non-empty-array<int, "x">`.
    $_ = $r;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_strict_narrows_mixed_category_needle.phpt. See README.md.
//
// in_array($needle, [...], true) — with the strict 3rd argument — may safely
// narrow a needle whose current type spans both strings and ints down to the
// haystack's literal-int union, since strict (===) comparison rules out the
// cross-type loose-equality matches (e.g. string "1" vs int 1) that make
// this unsafe without the strict flag.

namespace MirInArrayStrictNarrowsMixedCategoryNeedle;

use function PHPStan\Testing\assertType;

function test(int|string $x): void {
    if (in_array($x, [1, 2], true)) {
        assertType('1|2', $x);
        $_ = $x;
    }
}

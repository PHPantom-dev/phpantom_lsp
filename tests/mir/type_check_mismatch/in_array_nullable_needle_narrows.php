<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_nullable_needle_narrows.phpt. See README.md.
//
// in_array() without strict comparison can still narrow a nullable
// string/int needle — null only loosely matches a falsy haystack literal (0,
// "", "0"), so a haystack with none of those proves a match wasn't null.
// When the haystack DOES contain a falsy literal, null can't be ruled out
// and no narrowing happens.

namespace MirInArrayNullableNeedleNarrows;

use function PHPStan\Testing\assertType;

/** @param "a"|"b"|null $mode */
function test_nullable_narrows_no_falsy_literal(?string $mode): void {
    if (in_array($mode, ['a', 'b'])) {
        assertType('"a"|"b"', $mode);
        $_ = $mode;
    }
}

/** @param "a"|"0"|null $mode */
function test_nullable_no_narrow_with_falsy_literal(?string $mode): void {
    if (in_array($mode, ['a', '0'])) {
        assertType('"a"|"0"', $mode); // mir says `"a"|"0"|null`; `null` is loosely equal to neither `'a'` nor `'0'`.
        $_ = $mode;
    }
}

/** @param 1|2|null $mode */
function test_nullable_int_narrows(?int $mode): void {
    if (in_array($mode, [1, 2])) {
        assertType('1|2', $mode);
        $_ = $mode;
    }
}

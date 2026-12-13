<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/count_strlen_narrows_to_empty.phpt. See README.md.
//
// count()/strlen() comparisons that prove length === 0 narrow arrays/strings
// to their empty variants, symmetric with the non-empty direction.

namespace MirCountStrlenNarrowsToEmpty;

use function PHPStan\Testing\assertType;

/** @param list<int>|non-empty-array<string, int> $arr */
function test_count_identical_zero_narrows(array $arr): void {
    if (count($arr) === 0) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_count_less_than_one_narrows(array $arr): void {
    if (count($arr) < 1) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_count_less_or_equal_zero_narrows(array $arr): void {
    if (count($arr) <= 0) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_count_not_greater_than_zero_narrows(array $arr): void {
    if (!(count($arr) > 0)) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_count_not_greater_or_equal_one_narrows(array $arr): void {
    if (!(count($arr) >= 1)) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_zero_identical_count_narrows(array $arr): void {
    if (0 === count($arr)) {
        assertType('array{}', $arr);
        $_ = $arr;
    }
}

/** @param list<int>|non-empty-array<string, int> $arr */
function test_count_not_identical_positive_false_branch_narrows(array $arr): void {
    if (count($arr) !== 3) {
        return;
    }
    assertType('array{0: int, 1: int, 2: int}|non-empty-array<string, int>', $arr);
    $_ = $arr;
}

// `numeric-string` can never be "" (is_numeric('') is false in PHP), so this
// branch is actually unreachable for either atom -- neither can be tightened
// to an empty value, and the "don't collapse to an empty union" guard leaves
// the type unchanged rather than asserting an impossible narrower type.
/** @param non-empty-string|numeric-string $s */
function test_strlen_identical_zero_narrows(string $s): void {
    if (strlen($s) === 0) {
        assertType('never', $s); // mir says `non-empty-string|numeric-string`; the branch cannot be reached.
        $_ = $s;
    }
}

/** @param non-empty-string|numeric-string $s */
function test_strlen_less_than_one_narrows(string $s): void {
    if (strlen($s) < 1) {
        assertType('never', $s); // mir says `non-empty-string|numeric-string`; the branch cannot be reached.
        $_ = $s;
    }
}

// count() already known to be non-empty: the empty branch is dead, but the
// variable's type must not collapse to an empty union.
/** @param non-empty-list<int> $arr */
function test_count_zero_on_already_non_empty_stays_unchanged(array $arr): void {
    if (count($arr) === 0) {
        assertType('never', $arr); // mir says `non-empty-list<int>`; the branch cannot be reached.
        $_ = $arr;
    }
}

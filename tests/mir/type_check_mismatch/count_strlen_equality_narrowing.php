<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/count_strlen_equality_narrowing.phpt. See README.md.
//
// count()/strlen() equality comparisons (===0, !==0, ==0, !=0, exact
// positive counts) narrow arrays/strings to non-empty variants, like the
// </>/<=/>= forms.

namespace MirCountStrlenEqualityNarrowing;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_count_not_identical_zero(array $arr): void {
    if (count($arr) !== 0) {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_count_not_equal_zero(array $arr): void {
    if (count($arr) != 0) {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_count_identical_zero_false_branch(array $arr): void {
    if (count($arr) === 0) {
        return;
    }
    assertType('non-empty-list<string>', $arr);
    $_ = $arr;
}

/** @param list<string> $arr */
function test_zero_not_identical_count(array $arr): void {
    if (0 !== count($arr)) {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_count_identical_exact_positive(array $arr): void {
    if (count($arr) === 3) {
        assertType('array{0: string, 1: string, 2: string}', $arr);
        $_ = $arr;
    }
}

function test_strlen_not_identical_zero(string $s): void {
    if (strlen($s) !== 0) {
        assertType('non-empty-string', $s);
        $_ = $s;
    }
}

function test_strlen_identical_zero(string $s): void {
    if (strlen($s) === 0) {
        assertType("''", $s); // mir says `string`.
        $_ = $s;
    }
}

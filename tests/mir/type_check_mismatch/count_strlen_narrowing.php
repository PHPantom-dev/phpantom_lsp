<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/count_strlen_narrowing.phpt. See README.md.
//
// count() > 0 and strlen() > 0 narrow arrays/strings to non-empty variants.

namespace MirCountStrlenNarrowing;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_count_gt_zero(array $arr): void {
    if (count($arr) > 0) {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_count_gte_one(array $arr): void {
    if (count($arr) >= 1) {
        assertType('non-empty-list<string>', $arr);
        $_ = $arr;
    }
}

/** @param array<string, int> $arr */
function test_count_array_gt_zero(array $arr): void {
    if (count($arr) > 0) {
        assertType('non-empty-array<string, int>', $arr);
        $_ = $arr;
    }
}

function test_strlen_gt_zero(string $s): void {
    if (strlen($s) > 0) {
        assertType('non-empty-string', $s);
        $_ = $s;
    }
}

function test_strlen_gte_one(string $s): void {
    if (strlen($s) >= 1) {
        assertType('non-empty-string', $s);
        $_ = $s;
    }
}

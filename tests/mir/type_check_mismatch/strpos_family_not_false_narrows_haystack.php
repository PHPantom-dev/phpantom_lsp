<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/strpos_family_not_false_narrows_haystack.phpt. See README.md.
//
// strpos()/stripos()/strrpos()/strripos() (and mb_ variants) compared with
// !== false / === false narrow the haystack like str_contains() does.

namespace MirStrposFamilyNotFalseNarrowsHaystack;

use function PHPStan\Testing\assertType;

function test_strpos_not_false(string $s): void {
    if (strpos($s, 'x') !== false) {
        $_ = $s;
    }
}

function test_false_not_strpos(string $s): void {
    if (false !== strpos($s, 'x')) {
        $_ = $s;
    }
}

function test_mb_stripos_not_false(string $s): void {
    if (mb_stripos($s, 'x') !== false) {
        $_ = $s;
    }
}

function test_strrpos_equal_false_not_narrowed(string $s): void {
    if (strrpos($s, 'x') === false) {
        // Not found tells us nothing about $s itself.
        assertType('string', $s);
        $_ = $s;
    }
}

function test_empty_needle_not_narrowed(string $s): void {
    if (strpos($s, '') !== false) {
        // Empty needle is always found, so we can't narrow the haystack.
        assertType('string', $s);
        $_ = $s;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/str_contains_family_variable_literal_needle_narrows.phpt. See README.md.
//
// str_contains/str_starts_with/str_ends_with resolve a needle argument
// that's a variable already narrowed to a single non-empty literal string,
// same as passing the literal inline.

namespace MirStrContainsFamilyVariableLiteralNeedleNarrows;

use function PHPStan\Testing\assertType;

function test_str_contains_variable_needle(string $s): void {
    $needle = 'x';
    if (str_contains($s, $needle)) {
        $_ = $s;
    }
}

function test_str_starts_with_variable_needle(string $s): void {
    $needle = 'prefix';
    if (str_starts_with($s, $needle)) {
        $_ = $s;
    }
}

function test_str_ends_with_variable_needle(string $s): void {
    $needle = 'suffix';
    if (str_ends_with($s, $needle)) {
        $_ = $s;
    }
}

function test_empty_variable_needle_not_narrowed(string $s): void {
    $needle = '';
    if (str_contains($s, $needle)) {
        // Empty needle always returns true, so we can't narrow the haystack.
        assertType('string', $s);
        $_ = $s;
    }
}

function test_not_narrowed_when_needle_is_not_a_literal(string $s, string $needle): void {
    // $needle is an unnarrowed string, not a proven literal — must not be
    // treated as non-empty.
    if (str_contains($s, $needle)) {
        assertType('string', $s);
        $_ = $s;
    }
}

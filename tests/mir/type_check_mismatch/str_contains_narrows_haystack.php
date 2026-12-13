<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/str_contains_narrows_haystack.phpt. See README.md.
//
// str_contains/str_starts_with/str_ends_with with a non-empty literal needle
// narrows the haystack to non-empty-string in the true branch.

namespace MirStrContainsNarrowsHaystack;

use function PHPStan\Testing\assertType;

function test_str_contains(string $s): void {
    if (str_contains($s, 'x')) {
        assertType('non-falsy-string', $s); // mir says `non-empty-string`.
        $_ = $s;
    }
}

function test_str_starts_with(string $s): void {
    if (str_starts_with($s, 'prefix')) {
        assertType('non-falsy-string', $s); // mir says `non-empty-string`.
        $_ = $s;
    }
}

function test_str_ends_with(string $s): void {
    if (str_ends_with($s, 'suffix')) {
        assertType('non-falsy-string', $s); // mir says `non-empty-string`.
        $_ = $s;
    }
}

function test_empty_needle_not_narrowed(string $s): void {
    if (str_contains($s, '')) {
        // Empty needle always returns true, so we can't narrow the haystack.
        assertType('string', $s);
        $_ = $s;
    }
}

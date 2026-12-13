<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/ctype_narrows_non_empty_string.phpt. See README.md.
//
// ctype_*() truthy result narrows a string argument to non-empty-string,
// since every ctype_*() function returns false on the empty string.

namespace MirCtypeNarrowsNonEmptyString;

use function PHPStan\Testing\assertType;

function test_ctype_digit(string $s): void {
    if (ctype_digit($s)) {
        assertType('numeric-string', $s); // mir says `non-empty-string`.
        $_ = $s;
    }
}

function test_ctype_alpha(string $s): void {
    if (ctype_alpha($s)) {
        $_ = $s;
    }
}

function test_false_branch_not_narrowed(string $s): void {
    if (ctype_digit($s)) {
        return;
    }
    assertType('string', $s);
    $_ = $s;
}

/** @param int|string $x */
function test_int_atom_untouched(mixed $x): void {
    if (ctype_digit($x)) {
        // ctype_digit(int) checks the ASCII/byte range, not decimal digits —
        // only the string atom is narrowed, int is passed through unchanged.
        assertType('int<48, 57>|int<256, max>|numeric-string', $x); // mir says `int|non-empty-string`.
        $_ = $x;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/string_truthy_narrows_to_non_empty.phpt. See README.md.
//
// Truthy check on string narrows to non-empty-string; falsy branch is
// ''|'0'. A nullable string truthy check additionally removes null in the
// true branch.

namespace MirStringTruthyNarrowsToNonEmpty;

use function PHPStan\Testing\assertType;

/** @param string $x */
function test_string(string $x): void {
    if ($x) {
        assertType('non-falsy-string', $x);
        $_ = $x;
    } else {
        assertType("''|'0'", $x);
        $_ = $x;
    }
}

/** @param string|null $y */
function test_nullable_string(string|null $y): void {
    if ($y) {
        assertType('non-falsy-string', $y);
        $_ = $y;
    } else {
        assertType("''|'0'|null", $y);
        $_ = $y;
    }
}

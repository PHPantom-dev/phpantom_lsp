<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_first_last_null_no_collapse_when_provably_non_empty.phpt. See README.md.
//
// array_key_first($arr)/array_key_last($arr) === null on an array already
// known to be exclusively non-empty must not collapse $arr to an empty union
// — same no-collapse guard count()/strlen() comparisons already have.

namespace MirArrayKeyFirstLastNullNoCollapseWhenProvablyNonEmpty;

use function PHPStan\Testing\assertType;

/** @param non-empty-array<string, int> $arr */
function test_key_first_null_on_already_non_empty(array $arr): void {
    if (array_key_first($arr) === null) {
        assertType('never', $arr); // mir says `non-empty-array<string, int>`; the branch cannot be reached.
        $_ = $arr;
    }
}

/** @param non-empty-array<string, int> $arr */
function test_key_last_null_on_already_non_empty(array $arr): void {
    if (null === array_key_last($arr)) {
        assertType('never', $arr); // mir says `non-empty-array<string, int>`; the branch cannot be reached.
        $_ = $arr;
    }
}

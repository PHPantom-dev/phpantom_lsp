<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/isset_false_branch_narrows_to_null.phpt. See README.md.
//
// `isset($x)` false branch narrows a plain, always-assigned variable to null
// — the only other reason isset() can be false. Mirrors the existing
// property/static-property counterparts, which already handle both branches.
// A non-nullable always-assigned parameter makes the false branch provably
// unreachable.

namespace MirIssetFalseBranchNarrowsToNull;

use function PHPStan\Testing\assertType;

function narrowsParamToNull(?string $x): void {
    if (!isset($x)) {
        assertType('null', $x);
        $_ = $x;
    } else {
        assertType('string', $x);
        $_ = $x;
    }
}

function nonNullableParamUnreachable(string $x): void {
    if (!isset($x)) {
        $_ = 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_callable_true_branch_preserves_string.phpt. See README.md.
//
// N5: is_callable() true branch must NOT diverge for string, array, or
// object atoms. Before the fix, narrow_to_callable() dropped those atoms and
// mark_diverges=true made the branch unreachable — diagnostics inside were
// silently suppressed.
// These tests detect wrong diverge by putting an ArgumentTypeCoercion inside
// the is_callable true branch. The diagnostic fires only when the branch is
// alive; if the branch is wrongly diverged it is suppressed and the test
// fails.

namespace MirIsCallableTrueBranchPreservesString;

use function PHPStan\Testing\assertType;

function needs_int(int $i): void {}

function test_string_branch_alive(string $fn): void {
    if (is_callable($fn)) {
        // Branch must be reachable: $fn is string so needs_int fires.
        // Before fix: branch diverges → suppressed → test fails.
        needs_int($fn);
    }
}

function test_array_branch_alive(array $pair): void {
    if (is_callable($pair)) {
        // Same: array must survive into the true branch.
        needs_int($pair);
    }
}

/** @param string|int $x */
function test_int_dropped_string_kept(mixed $x): void {
    if (is_callable($x)) {
        // After fix: $x is string (int dropped). needs_int(string) fires.
        // Before fix: branch diverges → suppressed → test fails.
        needs_int($x);
    }
}

/** @param string|callable $x */
function test_false_branch_keeps_string(mixed $x): void {
    if (!is_callable($x)) {
        // callable removed, string kept. Unchanged by this fix; sanity guard.
        assertType('string', $x);
        $_ = $x;
    }
}

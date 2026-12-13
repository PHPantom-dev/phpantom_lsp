<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_callable_callable_string_narrows.phpt. See README.md.
//
// N5 (false-branch fix): @mir-check verifies that callable-string is
// correctly removed from the !is_callable false branch and kept in the
// is_callable true branch. Uses type-check assertions instead of argument
// diagnostics so the narrowing result is directly observable without side-
// effect calls.

namespace MirIsCallableCallableStringNarrows;

use function PHPStan\Testing\assertType;

/** @param callable-string|int $x */
function test_is_callable_true_branch(mixed $x): void {
    if (is_callable($x)) {
        assertType('callable-string', $x);
        $_ = $x;
    }
}

/** @param callable-string|int $x */
function test_is_callable_false_branch(mixed $x): void {
    if (!is_callable($x)) {
        assertType('int', $x);
        $_ = $x;
    }
}

/** @param callable-string|string $x */
function test_mixed_string_types_false_branch(mixed $x): void {
    if (!is_callable($x)) {
        assertType('string', $x);
        $_ = $x;
    }
}

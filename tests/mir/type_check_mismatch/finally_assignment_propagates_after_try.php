<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/finally_assignment_propagates_after_try.phpt. See README.md.
//
// An assignment inside `finally` propagates to code after the try statement
// — finally always runs last, so its reassignment is authoritative

namespace MirFinallyAssignmentPropagatesAfterTry;

use function PHPStan\Testing\assertType;

function f(mixed $x): void {
    try {
        $x = 1;
    } finally {
        $x = "hello";
    }
    assertType('"hello"', $x); // mir says `string`.
    echo $x;
}

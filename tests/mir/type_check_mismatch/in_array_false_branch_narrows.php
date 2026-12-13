<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_false_branch_narrows.phpt. See README.md.
//
// in_array false-branch narrows a finite literal-union needle by removing
// matched values from the union.

namespace MirInArrayFalseBranchNarrows;

use function PHPStan\Testing\assertType;

/** @param "a"|"b"|"c"|"d" $mode */
function test_false_branch_removes_literals(string $mode): void {
    if (!in_array($mode, ['a', 'b'])) {
        assertType('"c"|"d"', $mode);
        $_ = $mode;
    }
}

/** @param 1|2|3|4|5 $code */
function test_false_branch_int(int $code): void {
    if (!in_array($code, [1, 2, 3])) {
        assertType('4|5', $code);
        $_ = $code;
    }
}

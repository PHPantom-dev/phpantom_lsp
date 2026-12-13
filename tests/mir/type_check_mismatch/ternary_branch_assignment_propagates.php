<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/ternary_branch_assignment_propagates.phpt. See README.md.
//
// A variable assigned inside both ternary branches is defined afterward —
// whichever branch actually runs still performs a real assignment

namespace MirTernaryBranchAssignmentPropagates;

use function PHPStan\Testing\assertType;

function f(bool $c): void {
    $y = $c ? ($z = "yes") : ($z = "no");
    assertType('"yes"|"no"', $z); // mir says `string`.
    echo $z;
}

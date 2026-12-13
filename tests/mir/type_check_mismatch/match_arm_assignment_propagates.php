<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/match_arm_assignment_propagates.phpt. See README.md.
//
// A variable assigned inside every match arm's body is defined afterward —
// exactly one arm runs (or PHP throws), so the assignment is real and
// permanent, not confined to a discarded branch context

namespace MirMatchArmAssignmentPropagates;

use function PHPStan\Testing\assertType;

function f(int $x): void {
    $y = match ($x) {
        1 => $z = "one",
        2 => $z = "two",
        default => $z = "other",
    };
    assertType('"one"|"two"|"other"', $z); // mir says `string`.
    echo $z;
}

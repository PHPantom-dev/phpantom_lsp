<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/backed_enum_int_value_comparison_narrows_case.phpt. See README.md.
//
// The `->value` comparison narrowing also applies to an int-backed enum, not
// just string-backed — the literal side is an int, not a string.

namespace MirBackedEnumIntValueComparisonNarrowsCase;

use function PHPStan\Testing\assertType;

enum Priority: int {
    case Low = 1;
    case Medium = 2;
    case High = 3;
}

function trueBranchNarrows(Priority $p): void {
    if ($p->value === 2) {
        assertType('Priority::Medium', $p);
        $_ = 1;
    }
}

function falseBranchExcludes(Priority $p): void {
    if ($p->value === 2) {
        return;
    }
    assertType('Priority::Low|Priority::High', $p);
    $_ = 1;
}

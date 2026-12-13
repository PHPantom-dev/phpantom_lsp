<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/negated_enum_case_check_narrows_type.phpt. See README.md.
//
// Sanity check that the negated enum-case narrowing fix actually narrows the
// variable's type (not just incidentally silencing the match check
// elsewhere): after excluding Status::Pending, $s is provably
// Status::Active|Status::Inactive.

namespace MirNegatedEnumCaseCheckNarrowsType;

use function PHPStan\Testing\assertType;

enum Status { case Active; case Inactive; case Pending; }

function foo(Status $s): void {
    if ($s === Status::Pending) {
        return;
    }
    assertType('Status::Active|Status::Inactive', $s);
    $_ = 1;
}

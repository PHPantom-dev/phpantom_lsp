<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_int_backed_from_return_type.phpt. See README.md.
//
// Int-backed enum ::from() returns the enum type, not mixed. Expected: no
// issue.

namespace MirEnumIntBackedFromReturnType;

use function PHPStan\Testing\assertType;

enum Priority: int {
    case Low = 1;
    case High = 2;
}

$p = Priority::from(1);
assertType('Priority::Low', $p); // mir says `Priority`.
echo $p->value;

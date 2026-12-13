<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_string_backed_from_return_type.phpt. See README.md.
//
// String-backed enum ::from() returns the enum type, not mixed. Expected: no
// issue.

namespace MirEnumStringBackedFromReturnType;

use function PHPStan\Testing\assertType;

enum Status: string {
    case Active = 'active';
    case Inactive = 'inactive';
}

$s = Status::from('active');
assertType('Status::Active', $s); // mir says `Status`.
echo $s->value;

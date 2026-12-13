<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_string_backed_tryfrom_return_type.phpt. See README.md.
//
// String-backed enum ::tryFrom() returns enum|null, not mixed. Expected: no
// issue.

namespace MirEnumStringBackedTryfromReturnType;

use function PHPStan\Testing\assertType;

enum Status: string {
    case Active = 'active';
    case Inactive = 'inactive';
}

$s = Status::tryFrom('active');
assertType('Status::Active', $s); // mir says `Status|null`.
if ($s !== null) {
    echo $s->value;
}

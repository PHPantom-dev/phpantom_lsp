<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_int_backed_tryfrom_return_type.phpt. See README.md.
//
// Int-backed enum ::tryFrom() returns enum|null, not mixed. Expected: no
// issue.

namespace MirEnumIntBackedTryfromReturnType;

use function PHPStan\Testing\assertType;

enum Priority: int {
    case Low = 1;
    case High = 2;
}

$p = Priority::tryFrom(99);
assertType('null', $p); // mir says `Priority|null`; no case has the value 99.
if ($p !== null) {
    echo $p->value;
}

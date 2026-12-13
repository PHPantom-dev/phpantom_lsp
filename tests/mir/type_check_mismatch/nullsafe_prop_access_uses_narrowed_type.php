<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/nullsafe_prop_access_uses_narrowed_type.phpt. See README.md.
//
// $obj?->prop after a null-check on $obj->prop must use the narrowed (non-
// null) type, matching the plain $obj->prop path.

namespace MirNullsafePropAccessUsesNarrowedType;

use function PHPStan\Testing\assertType;

class Box { public ?string $val = null; }
function f(Box $b): void {
    if ($b->val !== null) {
        $x = $b->val;
        assertType('string', $x);
        echo $x;
        $y = $b?->val;
        assertType('string', $y);
        echo $y;
    }
}

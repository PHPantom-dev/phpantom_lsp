<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/assert_if_true_narrows_through_nullsafe_method_call.phpt. See README.md.
//
// `@psalm-assert-if-true` used as an `if` condition on a NULLSAFE method-
// call receiver ($v?->isPositive($x)) never narrowed at all -- the narrowing
// dispatch had arms for MethodCall and StaticMethodCall but no
// NullsafeMethodCall, unlike taint.rs's taint-source check which already
// pairs both.

namespace MirAssertIfTrueNarrowsThroughNullsafeMethodCall;

use function PHPStan\Testing\assertType;

class Validator {
    /** @psalm-assert-if-true int $value */
    public function isPositive($value): bool {
        return true;
    }
}

function f(?Validator $v, $x): void {
    if ($v?->isPositive($x)) {
        assertType('int', $x);
        $_ = 1;
    }
}

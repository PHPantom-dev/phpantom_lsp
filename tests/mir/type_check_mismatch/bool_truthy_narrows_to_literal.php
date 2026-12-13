<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/bool_truthy_narrows_to_literal.phpt. See README.md.
//
// Truthy check on `bool` narrows to `true`; falsy check narrows to `false`.
// Both branches of `if ($boolVar)` should produce the literal type, not the
// wide bool.

namespace MirBoolTruthyNarrowsToLiteral;

use function PHPStan\Testing\assertType;

/** @param bool $x */
function test_bool_if(bool $x): void {
    if ($x) {
        assertType('true', $x);
        $_ = $x;
    } else {
        assertType('false', $x);
        $_ = $x;
    }
}

/** @param bool|null $y */
function test_nullable_bool(bool|null $y): void {
    if ($y) {
        assertType('true', $y);
        $_ = $y;
    } else {
        assertType('false|null', $y);
        $_ = $y;
    }
}

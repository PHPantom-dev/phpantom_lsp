<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_prop_mixed_narrows.phpt. See README.md.
//
// `is_int(self::$prop)` / `self::$prop === 42` / `self::$prop === 'x'` on an
// untyped (mixed) static property now narrow it, mirroring the instance-
// property siblings — the static-prop helpers had a leftover `is_mixed()`
// early return these already had removed.

namespace MirStaticPropMixedNarrows;

use function PHPStan\Testing\assertType;

class Box {
    public static $value;
}

function isIntNarrowsMixedStaticProp(): void {
    if (is_int(Box::$value)) {
        assertType('int', Box::$value);
        $_ = 1;
    }
}

function isIntFalseBranchLeavesMixedStaticProp(): void {
    if (!is_int(Box::$value)) {
        assertType('mixed~int', Box::$value); // mir says `mixed`.
        $_ = 1;
    }
}

function literalIntNarrowsMixedStaticProp(): void {
    if (Box::$value === 42) {
        assertType('42', Box::$value);
        $_ = 1;
    }
}

function literalStringNarrowsMixedStaticProp(): void {
    if (Box::$value === 'hello') {
        assertType("'hello'", Box::$value);
        $_ = 1;
    }
}

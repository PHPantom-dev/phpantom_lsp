<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/count_strlen_static_prop_narrows.phpt. See README.md.
//
// `count(self::$prop) op N`/`strlen(self::$prop) op N` (both orderings, and
// the equality operators) narrow a static property — `ScalarArgTarget` has
// no static-property variant, so these previously matched neither Var nor
// Prop on a static receiver and narrowed nothing.

namespace MirCountStrlenStaticPropNarrows;

use function PHPStan\Testing\assertType;

class Bag {
    /** @var array */
    public static $items;
    /** @var string */
    public static $name;
}

function countGreaterThanNarrows(): void {
    if (count(Bag::$items) > 0) {
        assertType('non-empty-array', Bag::$items);
        $_ = 1;
    }
}

function countOnRightSideNarrows(): void {
    if (0 < count(Bag::$items)) {
        assertType('non-empty-array', Bag::$items);
        $_ = 1;
    }
}

function countEqualityNarrows(): void {
    if (count(Bag::$items) === 5) {
        $_ = 1;
    }
}

function strlenGreaterThanNarrows(): void {
    if (strlen(Bag::$name) > 0) {
        assertType('non-empty-string', Bag::$name);
        $_ = 1;
    }
}

function strlenEqualityNarrows(): void {
    if (strlen(Bag::$name) === 5) {
        $_ = 1;
    }
}

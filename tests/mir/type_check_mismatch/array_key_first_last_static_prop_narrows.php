<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_first_last_static_prop_narrows.phpt. See README.md.
//
// `array_key_first(self::$prop) !== null` / `array_key_last(...) === null`
// narrow a static property — `ScalarArgTarget` has no static-property
// variant (tracked as S19), so these previously matched neither Var nor Prop
// on a static receiver and narrowed nothing.

namespace MirArrayKeyFirstLastStaticPropNarrows;

use function PHPStan\Testing\assertType;

class Box {
    /** @var array */
    public static $items = [];
}

class Bag {
    /** @var array<string, int>|non-empty-array<string, int> */
    public static $items = [];
}

function firstNotNullNarrowsNonEmpty(): void {
    if (array_key_first(Box::$items) !== null) {
        assertType('non-empty-array', Box::$items);
        $_ = 1;
    }
}

function lastIsNullNarrowsEmpty(): void {
    if (array_key_last(Bag::$items) === null) {
        assertType('array{}', Bag::$items);
        $_ = 1;
    }
}

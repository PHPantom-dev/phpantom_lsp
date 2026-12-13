<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/strpos_array_search_static_prop_narrows.phpt. See README.md.
//
// `strpos(self::$prop, 'x')` / `array_search(self::$prop, [...], true)`
// narrow a static property used as the haystack/needle argument —
// `ScalarArgTarget` has no static-property variant (tracked as S19), so
// these previously matched neither Var nor Prop on a static receiver and
// narrowed nothing.

namespace MirStrposArraySearchStaticPropNarrows;

use function PHPStan\Testing\assertType;

class Box {
    /** @var string */
    public static $tag = '';

    /** @var string */
    public static $needle = '';
}

function strposNarrowsStaticProp(): void {
    if (strpos(Box::$tag, 'x') !== false) {
        $_ = 1;
    }
}

function arraySearchNarrowsStaticProp(): void {
    if (array_search(Box::$needle, ['a', 'b'], true) !== false) {
        assertType('string', Box::$needle); // mir says `'a'|'b'`.
        $_ = 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/str_contains_family_static_prop_narrows.phpt. See README.md.
//
// `str_contains(self::$prop, 'x')` / `str_starts_with(...)` /
// `str_ends_with(...)` narrow a static property — ScalarArgTarget has no
// static-property variant (tracked as S19), so these previously matched
// neither Var nor Prop on a static receiver and narrowed nothing.

namespace MirStrContainsFamilyStaticPropNarrows;

use function PHPStan\Testing\assertType;

class Box {
    /** @var string */
    public static $value = '';
}

function strContainsNarrowsStaticProp(): void {
    if (str_contains(Box::$value, 'x')) {
        assertType('non-falsy-string', Box::$value); // mir says `non-empty-string`.
        $_ = 1;
    }
}

function strStartsWithNarrowsStaticProp(): void {
    if (str_starts_with(Box::$value, 'x')) {
        assertType('non-falsy-string', Box::$value); // mir says `non-empty-string`.
        $_ = 1;
    }
}

function strEndsWithNarrowsStaticProp(): void {
    if (str_ends_with(Box::$value, 'x')) {
        assertType('non-falsy-string', Box::$value); // mir says `non-empty-string`.
        $_ = 1;
    }
}

function emptyNeedleDoesNotNarrowStaticProp(): void {
    // An empty needle is trivially "found" at offset 0 even in an empty
    // haystack — no narrowing should happen.
    if (str_contains(Box::$value, '')) {
        assertType('string', Box::$value);
        $_ = 1;
    }
}

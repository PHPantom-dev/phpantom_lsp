<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/str_contains_static_prop_needle_narrows_haystack.phpt. See README.md.
//
// str_contains($haystack, Holder::$needle) narrows the haystack to non-
// empty-string when the needle is a static property already narrowed to a
// single non-empty string literal — expr_is_nonempty_string_literal only had
// var/instance-prop arms via ScalarArgTarget, no static-prop arm.

namespace MirStrContainsStaticPropNeedleNarrowsHaystack;

use function PHPStan\Testing\assertType;

class Holder {
    /** @var 'x' */
    public static string $needle = 'x';

    /** @var '' */
    public static string $emptyNeedle = '';
}

function test_str_contains_static_prop_needle(string $haystack): void {
    if (str_contains($haystack, Holder::$needle)) {
        $_ = $haystack;
    }
}

function test_strpos_static_prop_needle(string $haystack): void {
    if (strpos($haystack, Holder::$needle) !== false) {
        $_ = $haystack;
    }
}

function test_empty_static_prop_needle_not_narrowed(string $haystack): void {
    if (str_contains($haystack, Holder::$emptyNeedle)) {
        assertType('string', $haystack);
        $_ = $haystack;
    }
}

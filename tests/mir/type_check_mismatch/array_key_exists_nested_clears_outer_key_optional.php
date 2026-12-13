<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_nested_clears_outer_key_optional.phpt. See README.md.
//
// `array_key_exists('x', $arr['a'])` proves `$arr['a']` is a real array, so
// the outer key `a` is no longer optional — even when the inner key `x` is
// already declared present (so the recursive narrowing into `a`'s own value
// returns no change on its own, which previously meant the outer key's
// optionality was never cleared either).

namespace MirArrayKeyExistsNestedClearsOuterKeyOptional;

use function PHPStan\Testing\assertType;

/** @param array{a?: array{x: int}} $arr */
function f(array $arr): void {
    if (array_key_exists('x', $arr['a'])) {
        $val = $arr['a'];
        assertType('array{x: int}', $val); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?array{x: int}`)
        echo 1;
    }
}

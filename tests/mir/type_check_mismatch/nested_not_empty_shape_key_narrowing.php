<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/nested_not_empty_shape_key_narrowing.phpt. See README.md.
//
// `!empty($base['a']['b'])` proves both `$base['a']` present/non-null and
// `$base['a']['b']` present/truthy, but narrow_empty_shape_key only ever
// matched a single `ArrayAccess` node whose array was a bare variable — a
// nested `!empty()` bailed via that check as soon as the array was itself an
// ArrayAccess, so it narrowed nothing at any level, unlike its `isset()`
// sibling.

namespace MirNestedNotEmptyShapeKeyNarrowing;

use function PHPStan\Testing\assertType;

/** @param array{a: array{b: ?string}} $x */
function f(array $x): string {
    if (!empty($x['a']['b'])) {
        $b = $x['a']['b'];
        assertType('non-falsy-string', $b);
        return $b;
    }
    return '';
}

/** @param array{a?: array{b?: array{c?: string}}} $data */
function threeLevels(array $data): string {
    if (!empty($data['a']['b']['c'])) {
        $c = $data['a']['b']['c'];
        assertType('non-falsy-string', $c);
        return $c;
    }
    return "none";
}

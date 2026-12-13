<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/match_tagged_union_array_shape_discriminant_narrows_arms.phpt. See README.md.
//
// Tagged-union match arms narrow variant-specific array shapes.

namespace MirMatchTaggedUnionArrayShapeDiscriminantNarrowsArms;

use function PHPStan\Testing\assertType;

/**
 * @template T
 * @param T $x
 * @return T
 */
function id($x) {
    return $x;
}

/** @param array{type: 'a', foo: int}|array{type: 'b', bar: string} $x */
function f(array $x): void {
    $r = match ($x['type']) {
        'a' => id($x['foo']),
        'b' => id($x['bar']),
    };

    assertType('int|string', $r);
    $_ = $r;
}

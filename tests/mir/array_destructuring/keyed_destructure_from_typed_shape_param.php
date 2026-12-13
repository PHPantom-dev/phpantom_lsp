<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/keyed_destructure_from_typed_shape_param.phpt. See README.md.
//
// Keyed destructuring (`['a' => $a] = $arr`) against a shape-typed source
// must resolve each target's type from the matching property, not fall back
// to mixed.

namespace MirKeyedDestructureFromTypedShapeParam;

use function PHPStan\Testing\assertType;

/**
 * @param array{a: int, b: string} $arr
 */
function test(array $arr): void {
    ['a' => $a, 'b' => $b] = $arr;
    assertType('int', $a);
    echo 1;
    assertType('string', $b);
    echo 2;
}

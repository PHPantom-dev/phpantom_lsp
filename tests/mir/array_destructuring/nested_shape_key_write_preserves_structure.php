<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/nested_shape_key_write_preserves_structure.phpt. See README.md.
//
// A nested literal-key write (`$arr['a']['b'] = $v`) must update just that
// one inner property, leaving the rest of the outer shape's structure intact
// instead of collapsing the whole outer shape to a generic array.

namespace MirNestedShapeKeyWritePreservesStructure;

use function PHPStan\Testing\assertType;

/**
 * @param array{a: array{b: int}} $arr
 */
function two_levels(array $arr, int $n): void {
    $arr['a']['b'] = $n;
    assertType('array{a: array{b: int}}', $arr);
    echo 1;
}

/**
 * @param array{a: array{b: array{c: int}}} $arr
 */
function three_levels(array $arr, int $n): void {
    $arr['a']['b']['c'] = $n;
    assertType('array{a: array{b: array{c: int}}}', $arr);
    echo 1;
}

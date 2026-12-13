<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/spread_shape_widens_literal_keys.phpt. See README.md.
//
// Spreading a single, closed, string-keyed shape into a new array literal
// (`[...$a]`) preserves each key as its own literal instead of widening the
// key domain to a generic `string`.

namespace MirSpreadShapeWidensLiteralKeys;

use function PHPStan\Testing\assertType;

function test(): void {
    $a = ['x' => 1, 'y' => 2];
    $merged = [...$a];
    assertType('array{x: 1, y: 2}', $merged);
    $_ = $merged;
}

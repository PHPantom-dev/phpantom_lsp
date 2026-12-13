<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/list_destructure_from_literal_array.phpt. See README.md.
//
// Positional `list()`/`[$a, $b]` destructuring of a literal array must
// resolve each target's type from the source's per-index property, not fall
// back to mixed.

namespace MirListDestructureFromLiteralArray;

use function PHPStan\Testing\assertType;

function test(): void {
    [$a, $b] = ['x', 5];
    assertType("'x'", $a); // mir says `string`.
    echo 1;
    assertType('5', $b); // mir says `int`.
    echo 2;

    list($c, $d) = ['x', 5];
    assertType("'x'", $c); // mir says `string`.
    echo 3;
    assertType('5', $d); // mir says `int`.
    echo 4;
}

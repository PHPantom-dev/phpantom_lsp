<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/foreach_destructure_element_type_preserved.phpt. See README.md.
//
// `foreach ($arr as [$a, $b])` / `foreach ($arr as ['k' => $v])` must
// resolve each destructured variable's type from the iterated element type
// instead of hard-setting every one to `mixed` — analyze_foreach_stmt's else
// branch (for a non-plain-variable `fe.value`) never used the correctly-
// inferred `value_ty`, unlike a plain `list($a, $b) = $arr` assignment which
// already resolves per-element types via assign_to_target.

namespace MirForeachDestructureElementTypePreserved;

use function PHPStan\Testing\assertType;

function tuples(): void {
    $pairs = [[1, 'a'], [2, 'b'], [3, 'c']];
    foreach ($pairs as [$num, $letter]) {
        assertType('1|2|3', $num); // mir says `int`.
        echo $num;
        assertType("'a'|'b'|'c'", $letter); // mir says `string`.
        echo $letter;
    }
}

function keyedShapes(): void {
    $items = [['x' => 1, 'y' => 'a'], ['x' => 2, 'y' => 'b']];
    foreach ($items as ['x' => $x, 'y' => $y]) {
        assertType('1|2', $x); // mir says `int`.
        echo $x;
        assertType("'a'|'b'", $y); // mir says `string`.
        echo $y;
    }
}

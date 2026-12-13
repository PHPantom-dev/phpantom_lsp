<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_access_on_shape_union_merges_all_arms.phpt. See README.md.
//
// FN: indexing a union of shapes by a literal key returned only the FIRST
// matching union member's type for that key, discarding the other arms —
// `array{a: int}|array{a: string}` accessed via `$x['a']` gave `int` only.

namespace MirArrayAccessOnShapeUnionMergesAllArms;

use function PHPStan\Testing\assertType;

/** @param array{a: int}|array{a: string} $x */
function f(array $x): void {
    $v = $x['a'];
    assertType('int|string', $v);
    $_ = $v;
}

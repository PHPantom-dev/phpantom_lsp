<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_reduce_infers_return_type.phpt. See README.md.
//
// array_reduce infers the result type from the callback's return type, not
// bare mixed.

namespace MirArrayReduceInfersReturnType;

use function PHPStan\Testing\assertType;

/** @param list<int> $ints */
function sumInts(array $ints): void {
    $r = array_reduce($ints, fn(int $c, int $x): int => $c + $x, 0);
    assertType('int', $r);
    $_ = $r;
}

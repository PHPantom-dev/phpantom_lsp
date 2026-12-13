<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_arrow_return_preserves_key.phpt. See README.md.
//
// array_map with an arrow fn refines the result to array<sourceKey,
// callbackReturn>

namespace MirArrayMapArrowReturnPreservesKey;

use function PHPStan\Testing\assertType;

class Foo {}
/** @param array<string, Foo> $arr */
function test(array $arr): void {
    $r = array_map(fn(Foo $f): int => 1, $arr);
    assertType('array<string, 1>', $r); // mir says `array<string, positive-int>`.
    $_ = $r;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_unknown_callback_keeps_stub.phpt. See README.md.
//
// array_map with a bare callable param falls back to the generic stub array
// (no fabricated element type)

namespace MirArrayMapUnknownCallbackKeepsStub;

use function PHPStan\Testing\assertType;

/**
 * @param callable $cb
 * @param list<int> $nums
 */
function test(callable $cb, array $nums): void {
    $r = array_map($cb, $nums);
    assertType('list<mixed>', $r); // mir says `array`.
    $_ = $r;
}

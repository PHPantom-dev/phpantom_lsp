<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_null_callback_keeps_stub.phpt. See README.md.
//
// array_map(null, ...) zip mode is not modeled — the generic stub array is
// kept

namespace MirArrayMapNullCallbackKeepsStub;

use function PHPStan\Testing\assertType;

/**
 * @param list<int> $a
 * @param list<int> $b
 */
function test(array $a, array $b): void {
    $r = array_map(null, $a, $b);
    assertType('list<list{int|null, int|null}>', $r); // mir says `array`.
    $_ = $r;
}

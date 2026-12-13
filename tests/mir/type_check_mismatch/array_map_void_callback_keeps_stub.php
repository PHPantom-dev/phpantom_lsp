<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_void_callback_keeps_stub.phpt. See README.md.
//
// array_map with a void/never callback is degenerate — the generic stub
// array is kept

namespace MirArrayMapVoidCallbackKeepsStub;

use function PHPStan\Testing\assertType;

/** @param list<int> $nums */
function test(array $nums): void {
    $r = array_map(function (int $i): void { echo $i; }, $nums);
    assertType('list<null>', $r); // mir says `array`.
    $_ = $r;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_opaque_callback_unions_multiple_callers.phpt. See README.md.
//
// array_map's element type through an opaque `callable $cb` parameter is the
// union of every caller's concrete callback return type, not just the first
// one found.

namespace MirArrayMapOpaqueCallbackUnionsMultipleCallers;

use function PHPStan\Testing\assertType;

function apply(callable $cb, array $nums): array {
    $result = array_map($cb, $nums);
    assertType('array<mixed>', $result); // mir says `array<array-key, string|int>`; mir reads the callback from the function's callers.
    return $result;
}

function callerA(array $nums): void {
    apply(fn(int $x): string => (string) $x, $nums);
}

function callerB(array $nums): void {
    apply(fn(int $x): int => $x, $nums);
}

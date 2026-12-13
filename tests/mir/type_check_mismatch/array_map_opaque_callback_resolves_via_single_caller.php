<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_opaque_callback_resolves_via_single_caller.phpt. See README.md.
//
// array_map's element type resolves through an opaque `callable $cb`
// parameter by looking at the concrete closure a caller actually passes.

namespace MirArrayMapOpaqueCallbackResolvesViaSingleCaller;

use function PHPStan\Testing\assertType;

function apply(callable $cb, array $nums): array {
    $result = array_map($cb, $nums);
    assertType('array<mixed>', $result); // mir says `array<array-key, string>`; mir reads the callback from the function's callers.
    return $result;
}

function useIt(array $nums): void {
    apply(fn(int $x): string => (string) $x, $nums);
}

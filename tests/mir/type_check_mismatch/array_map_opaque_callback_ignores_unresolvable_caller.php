<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_opaque_callback_ignores_unresolvable_caller.phpt. See README.md.
//
// A caller that forwards its own opaque callback (itself unresolvable) must
// not poison the result to the generic `array` fallback — only resolvable
// callers contribute to the union.

namespace MirArrayMapOpaqueCallbackIgnoresUnresolvableCaller;

use function PHPStan\Testing\assertType;

function apply(callable $cb, array $nums): array {
    $result = array_map($cb, $nums);
    assertType('array<mixed>', $result); // mir says `array<array-key, string>`; mir reads the callback from the function's callers.
    return $result;
}

function resolvableCaller(array $nums): void {
    apply(fn(int $x): string => (string) $x, $nums);
}

function unresolvableCaller(callable $mystery, array $nums): void {
    apply($mystery, $nums);
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_opaque_callback_recursive_callee_no_hang.phpt. See README.md.
//
// A function that both applies its own opaque callback to array_map and
// recurses into itself (forwarding that same opaque callback along) must
// resolve via its one concrete external caller without hanging or crashing —
// the recursive call site's forwarded `$cb` argument is itself unresolvable
// and is simply skipped, not treated as a cycle.

namespace MirArrayMapOpaqueCallbackRecursiveCalleeNoHang;

use function PHPStan\Testing\assertType;

function process(callable $cb, array $items): array {
    if (count($items) > 1) {
        return process($cb, array_slice($items, 1));
    }
    $result = array_map($cb, $items);
    assertType('array<mixed>', $result); // mir says `array<array-key, string>`; mir reads the callback from the function's callers.
    return $result;
}

function useIt(array $items): void {
    process(fn(int $x): string => (string) $x, $items);
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_opaque_callback_resolves_cross_file_caller.phpt. See README.md.
//
// The opaque-callback caller scan is workspace-wide, not file-local: a
// caller in a different file must still resolve the callback's return type.

// lib.php
namespace MirArrayMapOpaqueCallbackResolvesCrossFileCaller;

use function PHPStan\Testing\assertType;

function apply(callable $cb, array $nums): array {
    $result = array_map($cb, $nums);
    assertType('array<mixed>', $result); // mir says `array<array-key, string>`; mir reads the callback from the function's callers.
    return $result;
}

// app.php
namespace MirArrayMapOpaqueCallbackResolvesCrossFileCaller;

function useIt(array $nums): void {
    apply(fn(int $x): string => (string) $x, $nums);
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/compact_return_type.phpt. See README.md.
//
// compact('a', 'b', ...) builds a precise shape from each string-literal
// name's current variable type instead of a generic array. A possibly-
// undefined variable's key is marked optional (compact() silently omits an
// undefined name rather than including it as null). Falls back to the stub
// for a non-literal/spread name.

namespace MirCompactReturnType;

use function PHPStan\Testing\assertType;

function test_compact_precise_shape(string $name, int $age): void {
    assertType('array{name: string, age: int}', compact('name', 'age'));
    $_ = compact('name', 'age');
}

function test_compact_possibly_undefined_is_optional(bool $cond, string $name): void {
    if ($cond) {
        $renamed = $name;
    }
    assertType('array{renamed?: string}', compact('renamed'));
    $_ = compact('renamed');
}

function test_compact_dynamic_name_fallback(string $key): void {
    assertType('array<string, mixed>', compact($key)); // mir says `array`.
    $_ = compact($key);
}

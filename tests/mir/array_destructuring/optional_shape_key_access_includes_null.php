<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/optional_shape_key_access_includes_null.phpt. See README.md.
//
// Reading an optional shape key (`array{b?: string}`) must widen the result
// type with null — an optional key may genuinely be absent at runtime, so
// treating it as always-present is unsound.

namespace MirOptionalShapeKeyAccessIncludesNull;

use function PHPStan\Testing\assertType;

/**
 * @param array{a: int, b?: string} $arr
 */
function test(array $arr): void {
    $b = $arr['b'];
    assertType('string|null', $b);
    echo 1;
}

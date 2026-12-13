<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/identical_empty_array_keeps_open_and_optional_shapes.phpt. See README.md.
//
// `$row !== []` must keep shapes that can still be non-empty: a shape whose
// keys are all optional, and an open shape. Only the closed empty shape is
// dropped.

namespace MirIdenticalEmptyArrayKeepsOpenAndOptionalShapes;

use function PHPStan\Testing\assertType;

/** @param array{a?: int}|array{} $row */
function optional_keys(array $row): void {
    if ($row !== []) {
        $v = $row;
        assertType('array{a: int}', $v); // SKIP A shape whose only key is optional and is known non-empty keeps the key optional (PHPantom gives `non-empty-array{a?: int}`; mir says `array{a?: int}`)
        echo 1;
    }
}

/** @param array<string, int>|array{} $row */
function generic_array(array $row): void {
    if ($row !== []) {
        $v = $row;
        assertType('non-empty-array<string, int>', $v);
        echo 1;
    }
}

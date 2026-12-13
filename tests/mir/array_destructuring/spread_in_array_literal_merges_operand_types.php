<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/spread_in_array_literal_merges_operand_types.phpt. See README.md.
//
// Spreading two string-keyed shapes into a literal (`[...$x, ...$y]`) merges
// into a precise shape with both operands' keys, not a generic
// `array<string, int|string>` (let alone `array<mixed, mixed>`).

namespace MirSpreadInArrayLiteralMergesOperandTypes;

use function PHPStan\Testing\assertType;

/**
 * @param array{a: int} $x
 * @param array{b: string} $y
 */
function test(array $x, array $y): void {
    $z = [...$x, ...$y];
    assertType('array{a: int, b: string}', $z);
    echo 1;
}

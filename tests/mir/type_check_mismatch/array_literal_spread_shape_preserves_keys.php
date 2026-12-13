<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_literal_spread_shape_preserves_keys.phpt. See README.md.
//
// Spreading a single, closed, string-keyed shape into an array literal (the
// `[...$defaults, ...$overrides]` config-merge idiom) preserves the precise
// shape instead of widening the whole literal to a generic array. An int-
// keyed spread source still falls back (renumbering isn't modeled).

namespace MirArrayLiteralSpreadShapePreservesKeys;

use function PHPStan\Testing\assertType;

/** @param array{a: int, b: string} $defaults */
function test_spread_preserves_shape(array $defaults): void {
    $merged = ['c' => true, ...$defaults];
    assertType('array{c: true, a: int, b: string}', $merged);
    $_ = $merged;
}

/** @param array{a: int} $first
 *  @param array{b: string} $second
 */
function test_two_spreads_merge(array $first, array $second): void {
    $merged = [...$first, ...$second];
    assertType('array{a: int, b: string}', $merged);
    $_ = $merged;
}

/** @param array{a: int, b: string} $defaults */
function test_later_key_overwrites_spread(array $defaults): void {
    $merged = [...$defaults, 'a' => 'overridden'];
    assertType('array{a: "overridden", b: string}', $merged);
    $_ = $merged;
}

/** @param list<int> $items */
function test_int_keyed_spread_falls_back(array $items): void {
    $merged = ['c' => true, ...$items];
    assertType('array{c: true, ...<int, int>}', $merged); // mir says `non-empty-array<"c"|int, true|int>`.
    $_ = $merged;
}

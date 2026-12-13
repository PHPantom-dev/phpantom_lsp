<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_write_literal_union_key_grows_shape.phpt. See README.md.
//
// `$arr[$k] = $v` with `$k` a union of literal string keys grows the shape
// by each key (as Psalm does): optional on an empty array outside a loop,
// definite otherwise. Int keys keep the generic path.

namespace MirArrayWriteLiteralUnionKeyGrowsShape;

use function PHPStan\Testing\assertType;

/**
 * @param array{first?: mixed, second?: mixed} $in
 * @return array{first?: int, second?: int}
 */
function optionsFromLoop(array $in): array {
    $options = [];
    foreach (['first', 'second'] as $name) {
        $value = $in[$name] ?? null;
        if (!\is_int($value) || $value < 1) {
            continue;
        }
        $options[$name] = $value;
    }
    return $options;
}

/** @param 'a'|'b' $k */
function emptyBase(string $k, int $v): void {
    $o = [];
    $o[$k] = $v;
    assertType('array{a: int}|array{b: int}', $o); // mir says `array{a?: int, b?: int}`; one entry per key the union allows.
    $_ = $o;
}

/** @param 'a'|'b' $k */
function populatedBase(string $k, int $v): void {
    $o = ['x' => 1, 'a' => 2];
    $o[$k] = $v;
    assertType('array{x: 1, a: int}|array{x: 1, a: 2, b: int}', $o); // mir says `array{x: 1, a: 2|int, b: int}`; one entry per key the union allows.
    $_ = $o;
}

function loopOverShape(string $s): int {
    $points = ['left' => $s, 'right' => $s];
    $out = [];
    foreach ($points as $side => $p) {
        $out[$side] = ['len' => strlen($p)];
    }
    assertType('array{left: array{len: int<0, max>}, right: array{len: int<0, max>}}', $out);
    return $out['left']['len'];
}

/** @param 1|2 $k */
function intKeys(int $k, int $v): void {
    $o = [];
    $o[$k] = $v;
    assertType('array{1: int}|array{2: int}', $o); // mir says `array<int, int>`; one entry per key the union allows.
    $_ = $o;
}

/** @param 'a'|string $k */
function nonLiteralKey(string $k, int $v): void {
    $o = [];
    $o[$k] = $v;
    assertType('non-empty-array<string, int>', $o); // mir says `array<string, int>`.
    $_ = $o;
}

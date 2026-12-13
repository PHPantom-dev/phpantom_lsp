<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/destructuring_merges_heterogeneous_union.phpt. See README.md.
//
// Destructuring assignment ([$a] = $x / ['a' => $a] = $x) merges every union
// member's contribution — a shape member no longer silently drops a co-
// existing array<K,V>/list<V> alternative's value type, same fix as plain
// array-access reads.

namespace MirDestructuringMergesHeterogeneousUnion;

use function PHPStan\Testing\assertType;

/** @param array{a: int}|array<string, string> $x */
function test_keyed_destructure(array $x): void {
    ['a' => $a] = $x;
    assertType('int|string', $a);
    $_ = $a;
}

/** @param array<string, int>|list<string> $x */
function test_positional_destructure(array $x): void {
    [$a] = $x;
    assertType('int|string', $a);
    $_ = $a;
}

/** @param array{a: int} $x */
function test_pure_shape_unaffected(array $x): void {
    ['a' => $a] = $x;
    assertType('int', $a);
    $_ = $a;
}

/** @param array<string, int> $x */
function test_pure_generic_unaffected(array $x): void {
    ['a' => $a] = $x;
    assertType('int', $a);
    $_ = $a;
}

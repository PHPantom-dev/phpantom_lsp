<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_access_merges_heterogeneous_union.phpt. See README.md.
//
// Reading a literal key off a heterogeneous array union (shape alongside a
// generic array/list/string) merges every union member's contribution
// instead of returning only the first matching atom's — a shape member no
// longer silently drops a co-existing array<K,V>/list<V> alternative's value
// type.

namespace MirArrayAccessMergesHeterogeneousUnion;

use function PHPStan\Testing\assertType;

/** @param array{a: int}|array<string, string> $x */
function test_shape_and_array(array $x): void {
    assertType('int|string', $x['a']);
    $_ = $x['a'];
}

/** @param array{0: int}|list<string> $x */
function test_shape_and_list(array $x): void {
    assertType('int|string', $x[0]);
    $_ = $x[0];
}

/** @param array{a: int} $x */
function test_pure_shape_unaffected(array $x): void {
    assertType('int', $x['a']);
    $_ = $x['a'];
}

/** @param array<string, int> $x */
function test_pure_generic_unaffected(array $x): void {
    assertType('int', $x['a']);
    $_ = $x['a'];
}

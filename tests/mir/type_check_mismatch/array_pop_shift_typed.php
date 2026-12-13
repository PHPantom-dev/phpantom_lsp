<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_pop_shift_typed.phpt. See README.md.
//
// array_pop/array_shift return the value type (not mixed) for typed
// collections; null-free for non-empty inputs.

namespace MirArrayPopShiftTyped;

use function PHPStan\Testing\assertType;

/** @param non-empty-list<string> $list */
function test_pop_non_empty_list(array $list): void {
    $v = array_pop($list);
    assertType('string', $v);
    $_ = $v;
}

/** @param non-empty-list<string> $list */
function test_shift_non_empty_list(array $list): void {
    $v = array_shift($list);
    assertType('string', $v);
    $_ = $v;
}

/** @param list<int> $list */
function test_pop_possibly_empty_list(array $list): void {
    $v = array_pop($list);
    assertType('int|null', $v);
    $_ = $v;
}

/** @param non-empty-array<string, int> $map */
function test_pop_non_empty_map(array $map): void {
    $v = array_pop($map);
    assertType('int', $v);
    $_ = $v;
}

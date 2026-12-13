<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_merge_lists.phpt. See README.md.
//
// array_merge on list inputs returns a list; non-empty if any input is non-
// empty.

namespace MirArrayMergeLists;

use function PHPStan\Testing\assertType;

/** @param list<string> $a
 *  @param list<int> $b */
function test_merge_lists(array $a, array $b): void {
    $r = array_merge($a, $b);
    assertType('list<string|int>', $r);
    $_ = $r;
}

/** @param non-empty-list<string> $a
 *  @param list<int> $b */
function test_merge_non_empty_first(array $a, array $b): void {
    $r = array_merge($a, $b);
    $_ = $r;
}

/** @param list<string> $a
 *  @param non-empty-list<int> $b */
function test_merge_non_empty_second(array $a, array $b): void {
    $r = array_merge($a, $b);
    $_ = $r;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_first_last_non_empty.phpt. See README.md.
//
// array_key_first/array_key_last return int|string (never null) for non-
// empty collections; int-only for list inputs.

namespace MirArrayKeyFirstLastNonEmpty;

use function PHPStan\Testing\assertType;

/** @param non-empty-list<string> $list */
function test_list_key_first(array $list): void {
    $k = array_key_first($list);
    assertType('int<0, max>', $k); // mir says `int`.
    $_ = $k;
}

/** @param non-empty-list<string> $list */
function test_list_key_last(array $list): void {
    $k = array_key_last($list);
    assertType('int<0, max>', $k); // mir says `int`.
    $_ = $k;
}

/** @param non-empty-array<string, int> $map */
function test_map_key_first(array $map): void {
    $k = array_key_first($map);
    assertType('string', $k); // mir says `int|string`; the keys of `array<string, int>` are read as written, as PHPStan reads them.
    $_ = $k;
}

/** @param non-empty-array<string, int> $map */
function test_map_key_last(array $map): void {
    $k = array_key_last($map);
    assertType('string', $k); // mir says `int|string`; the keys of `array<string, int>` are read as written, as PHPStan reads them.
    $_ = $k;
}

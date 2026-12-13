<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_unique_non_empty.phpt. See README.md.
//
// array_unique preserves element types and non-empty status (keys may have
// gaps — not list).

namespace MirArrayUniqueNonEmpty;

use function PHPStan\Testing\assertType;

/** @param non-empty-list<string> $items */
function test_non_empty_list(array $items): void {
    $r = array_unique($items);
    assertType('non-empty-array<int<0, max>, string>', $r); // mir says `non-empty-array<int, string>`.
    $_ = $r;
}

/** @param list<string> $items */
function test_possibly_empty_list(array $items): void {
    $r = array_unique($items);
    assertType('array<int<0, max>, string>', $r); // mir says `array<int, string>`.
    $_ = $r;
}

/** @param non-empty-array<string, int> $map */
function test_non_empty_map(array $map): void {
    $r = array_unique($map);
    assertType('non-empty-array<string, int>', $r);
    $_ = $r;
}

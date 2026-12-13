<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_preserves_list.phpt. See README.md.
//
// array_map() on a list returns a list; on a non-empty-list returns a non-
// empty-list.

namespace MirArrayMapPreservesList;

use function PHPStan\Testing\assertType;

/** @param list<string> $strs */
function test_list(array $strs): void {
    $result = array_map('strtoupper', $strs);
    assertType('list<uppercase-string>', $result); // mir says `list<string>`.
    $_ = $result;
}

/** @param non-empty-list<string> $strs */
function test_non_empty_list(array $strs): void {
    $result = array_map('strtoupper', $strs);
    assertType('non-empty-list<uppercase-string>', $result); // mir says `non-empty-list<string>`.
    $_ = $result;
}

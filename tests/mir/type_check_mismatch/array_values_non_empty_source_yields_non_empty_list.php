<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_values_non_empty_source_yields_non_empty_list.phpt. See README.md.
//
// array_values on a non-empty array yields a non-empty-list

namespace MirArrayValuesNonEmptySourceYieldsNonEmptyList;

use function PHPStan\Testing\assertType;

/** @param non-empty-array<string, int> $map */
function test(array $map): void {
    $vals = array_values($map);
    assertType('non-empty-list<int>', $vals);
    $_ = $vals;
}

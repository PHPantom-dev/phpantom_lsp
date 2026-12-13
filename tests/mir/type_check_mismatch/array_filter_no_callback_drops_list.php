<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_filter_no_callback_drops_list.phpt. See README.md.
//
// array_filter without a callback keeps the value type but drops list-ness
// (gaps allowed)

namespace MirArrayFilterNoCallbackDropsList;

use function PHPStan\Testing\assertType;

/** @param list<int> $nums */
function test(array $nums): void {
    $r = array_filter($nums);
    assertType('array<int<0, max>, int>', $r); // mir says `array<int, int>`.
    $_ = $r;
}

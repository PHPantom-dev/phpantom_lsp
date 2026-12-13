<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/compound_concat_assign_to_array_offset_updates_tracked_type.phpt. See README.md.
//
// $arr['k'] .= 'x' analyzes the array-offset target instead of being treated
// as an opaque string.

namespace MirCompoundConcatAssignToArrayOffsetUpdatesTrackedType;

use function PHPStan\Testing\assertType;

function run(): void {
    $arr = ['k' => 'a'];
    $arr['k'] .= 'b';
    $x = $arr['k'];
    assertType("'ab'", $x);
    $_ = $x;
}

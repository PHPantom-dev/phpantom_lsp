<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/shape_key_overwrite_preserves_other_keys.phpt. See README.md.
//
// FN: assigning to an existing shape key widened the entire shape into a
// generic array, discarding the precise types of all its OTHER keys.

namespace MirShapeKeyOverwritePreservesOtherKeys;

use function PHPStan\Testing\assertType;

function f(): void {
    $arr = ['a' => 1, 'b' => 'str'];
    $arr['a'] = 2;
    $b = $arr['b'];
    assertType("'str'", $b); // mir says `string`.
    $_ = $b;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_false_branch_clears_outer_key_optional.phpt. See README.md.
//
// `!array_key_exists('x', $arr['a'])`'s false branch also proves `$arr['a']`
// is a real array (evaluating array_key_exists's second argument required
// it) — the outer key `a` must no longer be optional there either, mirroring
// the already-correct true-branch clearing.

namespace MirArrayKeyExistsFalseBranchClearsOuterKeyOptional;

use function PHPStan\Testing\assertType;

/** @param array{a?: array{x?: int}} $arr */
function f(array $arr): void {
    if (!array_key_exists('x', $arr['a'])) {
        assertType('array{a: array{x?: int}}', $arr); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array{a?: array{x?: int}}`)
        $val = $arr['a'];
        assertType('array{x?: int}', $val); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?array{}`)
        echo 1;
    }
}

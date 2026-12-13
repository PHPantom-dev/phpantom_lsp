<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/null_coalesce_assign_definitely_present_key.phpt. See README.md.
//
// `$arr['a'] ??= $v` on a shape that provably already has a non-optional,
// non-null 'a' never runs its right-hand side — the result must stay exactly
// the existing value, not a union with the never-assigned right-hand side.

namespace MirNullCoalesceAssignDefinitelyPresentKey;

use function PHPStan\Testing\assertType;

function test(): void {
    $arr = ['a' => 5];
    $arr['a'] ??= 99;
    assertType('array{a: 5}', $arr); // SKIP T29: Definite vs possible variable existence tracking (PHPantom gives `array{a: 5|99}`)
    $_ = $arr;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/null_coalesce_assign_definitely_absent_key.phpt. See README.md.
//
// `$arr['a'] ??= $v` on a shape that provably lacks key 'a' behaves like the
// existing undefined-variable case: the right-hand side always runs, so the
// result is exactly `$v`'s type — not a union with the `mixed` a plain read
// of a definitely-absent offset would otherwise produce.

namespace MirNullCoalesceAssignDefinitelyAbsentKey;

use function PHPStan\Testing\assertType;

function test(): void {
    $arr = [];
    $arr['a'] ??= 1;
    assertType('array{a: 1}', $arr);
    $_ = $arr;
}

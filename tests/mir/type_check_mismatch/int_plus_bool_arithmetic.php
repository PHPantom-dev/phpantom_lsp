<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/int_plus_bool_arithmetic.phpt. See README.md.
//
// FP: int + bool (e.g. `$i += 2 + isset($x)`) should infer int, not
// int|float. PHP always coerces bool→int in arithmetic; the result is never
// float.

namespace MirIntPlusBoolArithmetic;

use function PHPStan\Testing\assertType;

function test_isset(array $arr): void {
    $i = 0;
    $i += 2 + isset($arr['k']);
    assertType('int<2, 3>', $i); // mir says `int`.
    $_ = $i;
}

function test_bool_param(bool $flag): void {
    $n = 1 + $flag;
    assertType('int<1, 2>', $n); // mir says `int`.
    $_ = $n;
}

function test_bool_plus_bool(bool $a, bool $b): void {
    $n = $a + $b;
    assertType('int<0, 2>', $n); // mir says `int`.
    $_ = $n;
}

function test_null_plus_int(int $n): void {
    $v = null + $n;
    assertType('int', $v);
    $_ = $v;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/bitwise_string_preserving_result_type.phpt. See README.md.
//
// FALSE POSITIVE reproducer. PHP's `~`, `&`, `|`, `^` return `string` (byte-
// wise) when all operands are `string`, not `int`. mir previously hardcoded
// `int` for these operators, so `bin2hex(~$bytes)` flagged a bogus
// PossiblyInvalidArgument. `<<`/`>>` always coerce to int regardless of
// operand type, so they keep the old int-only behavior.

namespace MirBitwiseStringPreservingResultType;

use function PHPStan\Testing\assertType;

function bitwiseNotStringIntoStringParam(string $bytes): string {
    return bin2hex(~$bytes);
}

function bitwiseNotStringResultType(string $bytes): void {
    $r = ~$bytes;
    assertType('string', $r);
    $_ = $r;
}

function bitwiseAndStrings(string $a, string $b): void {
    $r = $a & $b;
    assertType('string', $r);
    $_ = $r;
}

function bitwiseOrStrings(string $a, string $b): void {
    $r = $a | $b;
    assertType('string', $r);
    $_ = $r;
}

function bitwiseXorStrings(string $a, string $b): void {
    $r = $a ^ $b;
    assertType('string', $r);
    $_ = $r;
}

function bitwiseNotIntStaysInt(int $n): void {
    $r = ~$n;
    assertType('int', $r);
    $_ = $r;
}

function bitwiseAndMixedTypesStaysInt(string $a, int $b): void {
    $r = $a & $b;
    assertType('int', $r);
    $_ = $r;
}

function shiftLeftStringsStaysInt(string $a, string $b): void {
    $r = $a << $b;
    assertType('int', $r);
    $_ = $r;
}

function shiftRightStringsStaysInt(string $a, string $b): void {
    $r = $a >> $b;
    assertType('int', $r);
    $_ = $r;
}

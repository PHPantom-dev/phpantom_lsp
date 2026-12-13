<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_bool_float_null_coercion.phpt. See README.md.
//
// PHP casts non-string/int array keys to their canonical form: bool -> 0/1,
// float -> truncated int, null -> "". Both a keyed write (`$arr[key] = …`)
// and an array literal (`[key => …]`) must apply the same casting instead of
// keeping the raw bool/float/null value as the key type.

namespace MirArrayKeyBoolFloatNullCoercion;

use function PHPStan\Testing\assertType;

function writeBoolKey(): void {
    $arr = [];
    $arr[true] = 1;
    assertType('array{1: 1}', $arr);
    $_ = $arr;
}

function writeFloatKey(): void {
    $arr = [];
    $arr[1.9] = 1;
    assertType('array{1: 1}', $arr);
    $_ = $arr;
}

function writeNullKey(): void {
    $arr = [];
    $arr[null] = 1;
    assertType("array{'': 1}", $arr); // SKIP A `null`, `true` or float array key is not cast to the key PHP stores (PHPantom gives `non-empty-array<string, 1>`)
    $_ = $arr;
}

function literalBoolKey(): void {
    $arr = [true => 1];
    assertType('array{1: 1}', $arr);
    $_ = $arr;
}

function literalFloatKey(): void {
    $arr = [1.9 => 1];
    assertType('array{1: 1}', $arr);
    $_ = $arr;
}

function literalNullKey(): void {
    $arr = [null => 1];
    assertType("array{'': 1}", $arr);
    $_ = $arr;
}

function dynamicBoolKeyFallsBackToInt(bool $b): void {
    $arr = [$b => 1];
    assertType('non-empty-array<int, 1>', $arr); // SKIP A `null`, `true` or float array key is not cast to the key PHP stores (PHPantom gives `array<array-key, 1>`)
    $_ = $arr;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/count_chars_narrows_by_literal_mode.phpt. See README.md.
//
// FP-P13: count_chars($s, $mode)'s stub declares a flat `array|string` union
// regardless of $mode. Per the manual, mode 3 or 4 always returns a string
// and mode 0/1/2 always returns an array — narrow to the precise type when
// $mode is a literal int, mirroring the preg_split/filter_var literal-
// argument narrowing pattern.

namespace MirCountCharsNarrowsByLiteralMode;

use function PHPStan\Testing\assertType;

function needs_string(string $s): void {}

// Real-world repro: mode 3 fed straight into a string-only parameter used
// to raise a PossiblyInvalidArgument false positive.
function unique_chars(string $s): string {
    $unique = count_chars($s, 3);
    needs_string($unique);
    return $unique;
}

function test_mode3_is_string(string $s): void {
    $v = count_chars($s, 3);
    assertType('string', $v); // SKIP `count_chars()` does not take its return type from the mode (PHPantom gives `array<int>|string`)
    $_ = $v;
}

function test_mode4_is_string(string $s): void {
    $v = count_chars($s, 4);
    assertType('string', $v); // SKIP `count_chars()` does not take its return type from the mode (PHPantom gives `array<int>|string`)
    $_ = $v;
}

function test_mode0_is_array(string $s): void {
    $v = count_chars($s, 0);
    assertType('array<int|string, int>', $v); // SKIP `count_chars()` does not take its return type from the mode (PHPantom gives `array<int>|string`)
    $_ = $v;
}

function test_default_mode_is_array(string $s): void {
    $v = count_chars($s);
    assertType('array<int|string, int>', $v); // SKIP `count_chars()` does not take its return type from the mode (PHPantom gives `array<int>|string`)
    $_ = $v;
}

function test_dynamic_mode_falls_back_to_stub(string $s, int $mode): void {
    $v = count_chars($s, $mode);
    assertType('array<int|string, int>|string', $v);
    $_ = $v;
}

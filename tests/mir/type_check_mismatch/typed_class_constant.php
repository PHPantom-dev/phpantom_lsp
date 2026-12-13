<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/typed_class_constant.phpt. See README.md.
//
// N3: PHP 8.3 typed class constants — the declared type hint must be used
// when resolving Foo::CONST accesses, not mixed. This enables proper type-
// checking of constants and allows downstream InvalidArgument to fire when
// the wrong type is used.

namespace MirTypedClassConstant;

use function PHPStan\Testing\assertType;

class Config {
    const int MAX_RETRIES = 3;
    const string PREFIX = 'app_';
    const float PI = 3.14159;
    const bool ENABLED = true;
}

function test_int_constant(): void {
    $v = Config::MAX_RETRIES;
    assertType('3', $v); // mir says `int`.
    $_ = $v;
}

function test_string_constant(): void {
    $v = Config::PREFIX;
    assertType("'app_'", $v); // mir says `string`.
    $_ = $v;
}

function test_float_constant(): void {
    $v = Config::PI;
    assertType('3.14159', $v); // mir says `float`.
    $_ = $v;
}

function test_bool_constant(): void {
    $v = Config::ENABLED;
    assertType('bool', $v);
    $_ = $v;
}

function needs_string(string $s): void {}

function test_typed_const_triggers_invalid_argument(): void {
    needs_string(Config::MAX_RETRIES);
}

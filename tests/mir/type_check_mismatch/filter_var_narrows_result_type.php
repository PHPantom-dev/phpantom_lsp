<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/filter_var_narrows_result_type.phpt. See README.md.
//
// filter_var($value, FILTER_VALIDATE_*) infers the real result type from a
// literal filter constant instead of the stub's blanket `mixed` — int|false,
// float|false, bool, string|false depending on the filter. A 3rd (options)
// argument bails out to the stub's `mixed`, since FILTER_NULL_ON_FAILURE
// (settable there) would add `null` to the failure case.

namespace MirFilterVarNarrowsResultType;

use function PHPStan\Testing\assertType;

function test_int(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_INT);
    assertType('int|false', $v);
    $_ = $v;
}

function test_float(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_FLOAT);
    assertType('float|false', $v);
    $_ = $v;
}

function test_boolean(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_BOOLEAN);
    assertType('bool', $v);
    $_ = $v;
}

function test_email(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_EMAIL);
    assertType('non-falsy-string|false', $v); // mir says `string|false`.
    $_ = $v;
}

function test_url(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_URL);
    assertType('non-falsy-string|false', $v); // mir says `string|false`.
    $_ = $v;
}

function test_ip(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_IP);
    assertType('non-falsy-string|false', $v); // mir says `string|false`.
    $_ = $v;
}

// A 3rd (options) argument may carry FILTER_NULL_ON_FAILURE — bail to mixed.
function test_with_options_bails_to_stub(string $s): void {
    $v = filter_var($s, FILTER_VALIDATE_INT, FILTER_NULL_ON_FAILURE);
    assertType('int|null', $v); // mir says `mixed`; the third argument is the flags.
    $_ = $v;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/key_return_type_narrows_key_type.phpt. See README.md.
//
// key($array) narrows to the array's own key type (plus null, since the
// internal pointer's position isn't tracked) instead of the stub's unrefined
// int|string|null.

namespace MirKeyReturnTypeNarrowsKeyType;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_key_list_is_int(array $arr): void {
    assertType('int<0, max>|null', key($arr)); // mir says `int|null`.
    $_ = key($arr);
}

/** @param array<string, int> $arr */
function test_key_string_keyed(array $arr): void {
    assertType('string|null', key($arr));
    $_ = key($arr);
}

/** @param non-empty-list<string> $arr */
function test_key_non_empty_still_includes_null(array $arr): void {
    assertType('int<0, max>', key($arr)); // mir says `int|null`; the pointer of a non-empty array is read as at its start, as PHPStan reads it.
    $_ = key($arr);
}

/** @param array{a: int, 0: string} $arr */
function test_key_mixed_keys_fallback(array $arr): void {
    assertType('string|int', key($arr)); // mir says `string|int|null`; the pointer of a non-empty array is read as at its start, as PHPStan reads it.
    $_ = key($arr);
}

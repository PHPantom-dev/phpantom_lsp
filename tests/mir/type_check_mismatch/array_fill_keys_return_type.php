<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_fill_keys_return_type.phpt. See README.md.
//
// array_fill_keys uses the values of $keys as result keys and $value as each
// result value; non-empty $keys produces a non-empty result.

namespace MirArrayFillKeysReturnType;

use function PHPStan\Testing\assertType;

/** @param non-empty-list<string> $keys */
function test_non_empty_string_keys(array $keys, int $value): void {
    $result = array_fill_keys($keys, $value);
    assertType('non-empty-array<string, int>', $result);
    $_ = $result;
}

/** @param list<string> $keys */
function test_possibly_empty_keys(array $keys, bool $value): void {
    $result = array_fill_keys($keys, $value);
    assertType('array<string, bool>', $result);
    $_ = $result;
}

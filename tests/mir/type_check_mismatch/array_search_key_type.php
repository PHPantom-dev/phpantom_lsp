<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_search_key_type.phpt. See README.md.
//
// array_search narrows the return key type from the haystack: list →
// int|false, array<string,T> → string|false.

namespace MirArraySearchKeyType;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_search_list(array $arr, string $needle): void {
    $key = array_search($needle, $arr);
    assertType('int<0, max>|false', $key); // mir says `int|false`.
    $_ = $key;
}

/** @param array<string, int> $arr */
function test_search_string_keyed(array $arr, int $needle): void {
    $key = array_search($needle, $arr);
    assertType('string|false', $key);
    $_ = $key;
}

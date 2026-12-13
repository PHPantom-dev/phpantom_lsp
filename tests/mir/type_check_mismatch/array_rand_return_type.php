<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_rand_return_type.phpt. See README.md.
//
// array_rand() narrows by a literal $num: omitted or 1 -> the array's key
// type alone (PHP 8 throws on empty input, never returns false); a literal
// count > 1 -> a non-empty-list of the key type. A non-literal $num falls
// back to the stub.

namespace MirArrayRandReturnType;

use function PHPStan\Testing\assertType;

/** @param non-empty-array<string, int> $arr */
function test_omitted_num(array $arr): void {
    assertType('string', array_rand($arr));
    $_ = array_rand($arr);
}

/** @param non-empty-list<int> $arr */
function test_literal_num_one(array $arr): void {
    assertType('int<0, max>', array_rand($arr, 1)); // mir says `int`.
    $_ = array_rand($arr, 1);
}

/** @param non-empty-array<string, int> $arr */
function test_literal_num_multiple(array $arr): void {
    $_ = array_rand($arr, 2);
}

/** @param non-empty-array<string, int> $arr */
function test_non_literal_num_fallback(array $arr, int $num): void {
    assertType('string|list<string>', array_rand($arr, $num)); // mir says `int|string|array`.
    $_ = array_rand($arr, $num);
}

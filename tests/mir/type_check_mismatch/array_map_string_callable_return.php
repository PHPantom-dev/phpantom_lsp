<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_string_callable_return.phpt. See README.md.
//
// array_map with a string callable resolves the named function's return type

namespace MirArrayMapStringCallableReturn;

use function PHPStan\Testing\assertType;

/** @param list<string> $words */
function test(array $words): void {
    $r = array_map('strtoupper', $words);
    assertType('list<uppercase-string>', $r); // mir says `list<string>`.
    $_ = $r;
}

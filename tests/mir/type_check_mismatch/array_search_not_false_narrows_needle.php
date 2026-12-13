<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_search_not_false_narrows_needle.phpt. See README.md.
//
// array_search($needle, $haystack) !== false narrows $needle like in_array()
// does; === false (not found) removes matched literals from a finite union.

namespace MirArraySearchNotFalseNarrowsNeedle;

use function PHPStan\Testing\assertType;

function test_string_literal_haystack(string $mode): void {
    if (array_search($mode, ['read', 'write', 'append']) !== false) {
        assertType('string', $mode); // mir says `"read"|"write"|"append"`.
        $_ = $mode;
    }
}

function test_int_literal_haystack(int $code): void {
    if (false !== array_search($code, [200, 201, 204])) {
        assertType('int', $code); // mir says `200|201|204`.
        $_ = $code;
    }
}

/** @param "a"|"b"|"c"|"d" $mode */
function test_false_branch_removes_literals(string $mode): void {
    if (array_search($mode, ['a', 'b']) === false) {
        assertType('"a"|"b"|"c"|"d"', $mode); // mir says `"c"|"d"`.
        $_ = $mode;
    }
}

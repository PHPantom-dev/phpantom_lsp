<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_list_typed_haystack_narrows.phpt. See README.md.
//
// in_array()'s haystack-literal extraction also recognizes a list<T>-typed
// haystack (not just a TKeyedArray shape) when its element type is itself a
// pure literal union, mirroring array_key_exists()'s TKeyedArray-vs-list
// coverage pattern.

namespace MirInArrayListTypedHaystackNarrows;

use function PHPStan\Testing\assertType;

/** @param list<'a'|'b'> $arr */
function test_list_haystack_narrows(string $mode, array $arr): void {
    if (in_array($mode, $arr)) {
        assertType('"a"|"b"', $mode);
        $_ = 1;
    }
}

/** @param non-empty-list<'a'|'b'|'c'> $arr */
function test_non_empty_list_haystack_narrows(string $mode, array $arr): void {
    if (in_array($mode, $arr)) {
        assertType('"a"|"b"|"c"', $mode);
        $_ = 1;
    }
}

/** @param list<string> $arr */
function test_non_literal_list_no_narrow(string $mode, array $arr): void {
    if (in_array($mode, $arr)) {
        assertType('string', $mode);
        $_ = 1;
    }
}

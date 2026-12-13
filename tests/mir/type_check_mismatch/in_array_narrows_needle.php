<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_narrows_needle.phpt. See README.md.
//
// in_array($needle, ['a', 'b', 'c']) true-branch narrows $needle to the
// literal union.

namespace MirInArrayNarrowsNeedle;

use function PHPStan\Testing\assertType;

function test_string_literal_haystack(string $mode): void {
    if (in_array($mode, ['read', 'write', 'append'])) {
        assertType('"read"|"write"|"append"', $mode);
        $_ = $mode;
    }
}

function test_int_literal_haystack(int $code): void {
    if (in_array($code, [200, 201, 204])) {
        assertType('200|201|204', $code);
        $_ = $code;
    }
}

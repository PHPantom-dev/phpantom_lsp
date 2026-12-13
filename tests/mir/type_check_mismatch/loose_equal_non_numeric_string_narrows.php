<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_equal_non_numeric_string_narrows.phpt. See README.md.
//
// `$x == 'lit'` with a non-empty, non-numeric literal narrows a union of
// strings, ints, floats and null like `===`: no int, float or null loosely
// equals it. A union with `bool` (`true == 'lit'`) or a numeric literal (`5
// == '5'`) isn't narrowed.

namespace MirLooseEqualNonNumericStringNarrows;

use function PHPStan\Testing\assertType;

/** @param 'foo'|'bar'|int $key */
function keys(string|int $key): void {
    if ($key == 'foo') {
        assertType('"foo"', $key);
        $_ = $key;
    }
    if ('foo' == $key || $key == 'bar') {
        return;
    }
    assertType('int', $key);
    $_ = $key;
}

function general(?string $s): void {
    if ($s == 'yes') {
        assertType('"yes"', $s);
        $_ = $s;
    }
}

function withBool(string|bool $v): void {
    if ($v == 'yes') {
        assertType("'yes'|true", $v); // mir says `string|bool`.
        $_ = $v;
    }
}

function numericLiteral(string|int $v): void {
    if ($v == '5') {
        assertType('numeric-string|int', $v); // mir says `string|int`.
        $_ = $v;
    }
}

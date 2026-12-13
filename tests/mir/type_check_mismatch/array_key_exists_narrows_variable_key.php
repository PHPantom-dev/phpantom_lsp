<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_narrows_variable_key.phpt. See README.md.
//
// `array_key_exists($key, $map)` narrows `$key` to the keys `$map` can hold:
// a string-keyed map drops the int half of `int|string`, a list keeps only
// ints, and a sealed shape turns a `string` key into its literal keys.

namespace MirArrayKeyExistsNarrowsVariableKey;

use function PHPStan\Testing\assertType;

function takesString(string $value): void {}

/** @param array<string, int> $values */
function stringKeys(int|string $key, array $values): void {
    if (array_key_exists($key, $values)) {
        assertType('string', $key);
        takesString($key);
    }
    takesString($key);
}

/** @param list<string> $values */
function listKeys(int|string $key, array $values): void {
    if (array_key_exists($key, $values)) {
        assertType('int<0, max>|(lowercase-string&numeric-string&uppercase-string)', $key); // mir says `int`.
        $_ = $key;
    }
}

function shapeKeys(string $key): void {
    $values = ['a' => 1, 'b' => 2];
    if (array_key_exists($key, $values)) {
        assertType('"a"|"b"', $key);
        $_ = $key;
    }
}

/** @param array<string, int> $values */
function numericStringKept(string $key, array $values): void {
    if (key_exists($key, $values)) {
        assertType('string', $key);
        $_ = $key;
    }
}

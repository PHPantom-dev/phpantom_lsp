<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/array_key_exists_nested_path_still_requires_the_key.phpt. See README.md.
//
// Negative counterpart: `array_key_exists()` on a nested path only narrows
// the key it actually checks — an unrelated optional sibling key is still
// nullable.

namespace MirArrayKeyExistsNestedPathStillRequiresTheKey;

use function PHPStan\Testing\assertType;

/** @param array{a: array{b?: string, c?: string}} $arr */
function f(array $arr): void {
    if (array_key_exists('b', $arr['a'])) {
        $c = $arr['a']['c'];
        assertType('string|null', $c);
        $_ = $c;
    }
}

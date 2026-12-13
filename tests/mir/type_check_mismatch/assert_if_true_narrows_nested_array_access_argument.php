<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/assert_if_true_narrows_nested_array_access_argument.phpt. See README.md.
//
// `@psalm-assert-if-true string $arr['a']['b']` targets a nested key path of
// the `$arr` parameter — `split_array_key_suffix` used to bail on a second
// `[` entirely, leaving the target name untouched (`"arr['a']['b']"`), which
// could never match a real declared parameter name, so the whole assertion
// silently no-oped for a nested path even though the single-key case worked.

namespace MirAssertIfTrueNarrowsNestedArrayAccessArgument;

use function PHPStan\Testing\assertType;

/**
 * @param array{a?: array{b?: string}} $config
 * @psalm-assert-if-true string $config['a']['b']
 */
function hasNestedStatus(array $config) {
    return isset($config['a']['b']);
}

/** @param array{a?: array{b?: string}} $c */
function test(array $c): void {
    if (hasNestedStatus($c)) {
        assertType('array{a: array{b: string}}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `never`)
        $_ = 1;
    }
}

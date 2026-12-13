<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/assert_if_true_narrows_array_access_argument.phpt. See README.md.
//
// `@psalm-assert-if-true string $arr['key']` targets a specific key of the
// `$arr` parameter, not the whole parameter — the assertion's target name
// was extracted verbatim including the bracket suffix (`"arr['key']"`),
// which could never match a real declared parameter name, so the whole
// assertion silently no-oped for this shape.

namespace MirAssertIfTrueNarrowsArrayAccessArgument;

use function PHPStan\Testing\assertType;

/**
 * @param array{status?: string} $config
 * @psalm-assert-if-true string $config['status']
 */
function hasStatus(array $config) {
    return isset($config['status']);
}

/** @param array{status?: string} $c */
function test(array $c): void {
    if (hasStatus($c)) {
        assertType('array{status: string}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `never`)
        $_ = 1;
    }
}

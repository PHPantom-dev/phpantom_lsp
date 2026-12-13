<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/assert_if_true_non_literal_nested_array_key_no_corruption.phpt. See README.md.
//
// `@psalm-assert-if-true string $config['a'][self::KEY]` (a nested path
// whose INNER key is non-literal) must leave the whole assertion a no-op,
// not partially split the path and corrupt the whole `$config` parameter's
// type — same no-corruption guarantee the single-key case already has,
// extended to a multi-segment path.

namespace MirAssertIfTrueNonLiteralNestedArrayKeyNoCorruption;

use function PHPStan\Testing\assertType;

class Config {
    const KEY = 'b';

    /**
     * @param array{a?: array{b?: string}} $config
     * @psalm-assert-if-true string $config['a'][self::KEY]
     */
    public static function hasNestedStatus(array $config): bool {
        return isset($config['a'][self::KEY]);
    }
}

/** @param array{a?: array{b?: string}} $c */
function test(array $c): void {
    if (Config::hasNestedStatus($c)) {
        assertType('array{a?: array{b?: string}}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `never`)
        $_ = 1;
    }
}

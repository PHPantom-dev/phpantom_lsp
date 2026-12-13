<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_prop_null_coalesce_fallback_narrows.phpt. See README.md.
//
// `(self::$prop ?? FALLBACK) !== FALLBACK` (and the loose `!=` sibling)
// narrows the static property to non-null, mirroring the existing plain-
// variable and instance-property counterparts.

namespace MirStaticPropNullCoalesceFallbackNarrows;

use function PHPStan\Testing\assertType;

class Foo {
    private static ?string $cache = null;

    public static function strictNotDefault(): void {
        if ((self::$cache ?? 'default') !== 'default') {
            assertType('string', self::$cache);
            $_ = self::$cache;
        }
    }

    public static function strictIsDefault(): void {
        if ((self::$cache ?? 'default') === 'default') {
            assertType('string|null', self::$cache);
            $_ = self::$cache;
        }
    }

    public static function looseNotDefault(): void {
        if ((self::$cache ?? 'default') != 'default') {
            assertType('string', self::$cache);
            $_ = self::$cache;
        }
    }
}

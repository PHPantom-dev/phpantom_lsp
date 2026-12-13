<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_prop_loose_null_narrows.phpt. See README.md.
//
// `self::$prop == null` / `!= null` (loose) narrow a static property, the
// loose-comparison counterpart of the already-existing strict `===`/`!==`
// static-property null narrowing.

namespace MirStaticPropLooseNullNarrows;

use function PHPStan\Testing\assertType;

class Config {
    /** @var string|null */
    public static $name = null;

    public static function falseBranchRemovesNull(): void {
        if (self::$name != null) {
            assertType('non-empty-string', self::$name); // mir says `string`.
            $_ = self::$name;
        }
    }

    public static function reversedOperandOrder(): void {
        if (null != self::$name) {
            assertType('non-empty-string', self::$name); // mir says `string`.
            $_ = self::$name;
        }
    }

    public static function trueBranchNarrowsToFalsy(): void {
        if (self::$name == null) {
            assertType("''|null", self::$name); // mir says `''|'0'|null`.
            $_ = self::$name;
        }
    }
}

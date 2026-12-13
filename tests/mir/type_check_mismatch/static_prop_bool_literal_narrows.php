<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_prop_bool_literal_narrows.phpt. See README.md.
//
// `self::$prop === true` / `=== false` narrow a static property to the
// matching bool literal (true branch) or exclude it (false branch), the
// bool-literal counterpart of the already-existing static-property
// int/string literal narrowing.

namespace MirStaticPropBoolLiteralNarrows;

use function PHPStan\Testing\assertType;

class Flags {
    public static bool $enabled = false;

    public static function checkTrueBranch(): void {
        if (self::$enabled === true) {
            assertType('true', self::$enabled);
            $_ = self::$enabled;
        }
    }

    public static function checkFalseBranch(): void {
        if (self::$enabled === false) {
            assertType('false', self::$enabled);
            $_ = self::$enabled;
        }
    }

    public static function checkReversedOperandOrder(): void {
        if (true === self::$enabled) {
            assertType('true', self::$enabled);
            $_ = self::$enabled;
        }
    }

    public static function checkNegatedFalseBranch(): void {
        if (self::$enabled !== true) {
            assertType('false', self::$enabled);
            $_ = self::$enabled;
        }
    }
}

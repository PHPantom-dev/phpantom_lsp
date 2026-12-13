<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_prop_literal_narrows.phpt. See README.md.
//
// `self::$prop === 'literal'` / `=== 42` narrow a static property to the
// literal (true branch) or exclude it (false branch), same as the instance-
// property `$this->prop` counterpart already does — only the null-check and
// instanceof narrowing families existed for static properties.

namespace MirStaticPropLiteralNarrows;

use function PHPStan\Testing\assertType;

class Config {
    public static string $env = 'prod';
    public static int $level = 1;

    public static function checkStringTrueBranch(): void {
        if (self::$env === 'staging') {
            assertType("'staging'", self::$env);
            $_ = self::$env;
        }
    }

    public static function checkStringReversedOperandOrder(): void {
        if ('staging' === self::$env) {
            assertType("'staging'", self::$env);
            $_ = self::$env;
        }
    }

    public static function checkIntTrueBranch(): void {
        if (self::$level === 2) {
            assertType('2', self::$level);
            $_ = self::$level;
        }
    }
}

class Bounded {
    /** @var 1|2|3 */
    public static int $value = 1;

    public static function excludesLiteralOnFalseBranch(): void {
        if (self::$value !== 1) {
            assertType('2|3', self::$value);
            $_ = self::$value;
        }
    }
}

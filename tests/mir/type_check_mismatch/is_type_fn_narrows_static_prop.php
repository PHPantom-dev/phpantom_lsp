<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_type_fn_narrows_static_prop.phpt. See README.md.
//
// `is_string(self::$prop)` / `is_numeric(static::$prop)` (and
// `method_exists` on a static-prop receiver) must narrow the static property
// like the already-correct instance-property and variable cases —
// narrow_prop_from_type_fn's dispatch never checked
// extract_static_prop_access.

namespace MirIsTypeFnNarrowsStaticProp;

use function PHPStan\Testing\assertType;

class Box {
    /** @var int|string */
    protected static $value = 0;

    public static function useIsString(): void {
        if (is_string(self::$value)) {
            assertType('string', self::$value);
            echo strlen(self::$value);
        }
    }

    public static function useIsNumeric(): int|float {
        if (is_numeric(static::$value)) {
            return static::$value + 0;
        }
        return 0;
    }
}

class WithMethod {
    protected static ?WithMethod $other = null;

    public static function useMethodExists(): void {
        if (method_exists(self::$other, 'useMethodExists')) {
            self::$other->useMethodExists();
        }
    }
}

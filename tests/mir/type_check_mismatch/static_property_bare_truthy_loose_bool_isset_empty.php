<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_property_bare_truthy_loose_bool_isset_empty.phpt. See README.md.
//
// Static properties (`self::$prop`/`static::$prop`) got zero narrowing for
// bare truthy (`if (self::$prop)`), loose bool (`== true`/`== false`),
// `isset()`, and `empty()` — every one of these dispatch arms checked
// `extract_var_name`/`extract_any_prop_access` but never
// `extract_static_prop_access`, unlike the full strict-equality/
// instanceof/is_a/array_key_exists static-property recipe set already
// present in this file.

namespace MirStaticPropertyBareTruthyLooseBoolIssetEmpty;

use function PHPStan\Testing\assertType;

class Holder {
    protected static ?string $name = null;

    public static function bareTruthy(): void {
        if (self::$name) {
            assertType('non-falsy-string', self::$name);
            $_ = 1;
        }
    }

    public static function looseBoolTrue(): void {
        if (self::$name == true) {
            assertType('non-falsy-string', self::$name);
            $_ = 1;
        }
    }

    public static function looseBoolFalse(): void {
        if (self::$name == false) {
            assertType("''|'0'|null", self::$name);
            $_ = 1;
        }
    }

    public static function issetNarrows(): void {
        if (isset(self::$name)) {
            assertType('string', self::$name);
            $_ = 1;
        }
    }

    public static function emptyNarrows(): void {
        if (!empty(self::$name)) {
            assertType('non-falsy-string', self::$name);
            $_ = 1;
        }
    }
}

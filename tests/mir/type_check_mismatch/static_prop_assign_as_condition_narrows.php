<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_prop_assign_as_condition_narrows.phpt. See README.md.
//
// `if (self::$prop = expr)` (assignment-as-condition) narrows the static
// property to truthy/falsy, mirroring the existing plain-variable and
// instance-property counterparts.

namespace MirStaticPropAssignAsConditionNarrows;

use function PHPStan\Testing\assertType;

class Foo {
    private static ?string $cache = null;

    public static function compute(): string {
        if (self::$cache = self::fetch()) {
            assertType('non-falsy-string', self::$cache);
            return self::$cache;
        } else {
            assertType("''|'0'|null", self::$cache);
            return 'default';
        }
    }

    private static function fetch(): ?string {
        return null;
    }
}

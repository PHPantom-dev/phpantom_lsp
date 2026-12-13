<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/enum_case_and_class_string_narrows_static_prop.phpt. See README.md.
//
// `self::$prop === EnumName::CaseName` and `self::$prop === Foo::class`
// (both operand orders, and `static::$prop`) must narrow the static property
// — the top-level dispatch guard treats any StaticPropertyAccess operand as
// a candidate enum-case node first; when that fails (a genuine property, not
// an enum case), it fell through to nothing instead of treating the property
// as a receiver and checking the other side for an enum-case or class-const
// target.

namespace MirEnumCaseAndClassStringNarrowsStaticProp;

use function PHPStan\Testing\assertType;

enum Status {
    case Active;
    case Inactive;
}
class Foo {}

class Box {
    protected static Status $s = Status::Active;
    protected static string $cls = Foo::class;

    public static function useEnumCase(): void {
        if (self::$s === Status::Active) {
            assertType('Status::Active', self::$s);
            echo "";
        }
    }

    public static function useEnumCaseReversed(): void {
        if (Status::Active === self::$s) {
            assertType('Status::Active', self::$s);
            echo "";
        }
    }

    public static function useClassString(): void {
        if (self::$cls === Foo::class) {
            assertType('\'MirEnumCaseAndClassStringNarrowsStaticProp\\\\Foo\'', self::$cls); // mir says `class-string<Foo>`; as PHPStan gives it.
            echo "";
        }
    }

    public static function useClassStringReversed(): void {
        if (Foo::class === self::$cls) {
            assertType('\'MirEnumCaseAndClassStringNarrowsStaticProp\\\\Foo\'', self::$cls); // mir says `class-string<Foo>`; as PHPStan gives it.
            echo "";
        }
    }
}

class ChildBox extends Box {
    public static function useViaStatic(): void {
        if (static::$s === Status::Active) {
            assertType('Status::Active', static::$s);
            echo "";
        }
    }
}

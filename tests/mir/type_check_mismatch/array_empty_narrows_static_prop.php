<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_empty_narrows_static_prop.phpt. See README.md.
//
// `self::$prop === []` (and loose `== []`, `static::$prop`) must narrow the
// static property to an empty/non-empty collection like the already-correct
// instance-property and variable cases — the enum-case/class-const dispatch
// guard (any StaticPropertyAccess operand) intercepted this comparison shape
// first and silently swallowed it before the array-empty arm ever ran, in
// both the strict and loose arms.

namespace MirArrayEmptyNarrowsStaticProp;

use function PHPStan\Testing\assertType;

class Bag {
    /** @var array<int> */
    protected static array $items = [];

    public static function useStrict(): void {
        if (self::$items === []) {
            assertType('array{}', self::$items);
            $_ = 1;
        } else {
            assertType('non-empty-array<int>', self::$items);
            $_ = 1;
        }
    }

    public static function useLoose(): void {
        if (self::$items == []) {
            assertType('array{}', self::$items);
            $_ = 1;
        }
    }
}

class ChildBag extends Bag {
    public static function useViaStatic(): void {
        if (static::$items !== []) {
            assertType('non-empty-array<int>', static::$items);
            $_ = 1;
        }
    }
}

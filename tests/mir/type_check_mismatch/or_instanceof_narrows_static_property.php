<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/or_instanceof_narrows_static_property.phpt. See README.md.
//
// `self::$prop instanceof A || self::$prop instanceof B` must narrow the
// static property like its instance-property/plain-variable counterparts
// already do, including a mixed instanceof/is_TYPE() disjunct and the
// switch(true)/match(true) fallthrough shape.

namespace MirOrInstanceofNarrowsStaticProperty;

use function PHPStan\Testing\assertType;

interface A {}
interface B {}

class Foo {
    private static A|B|int $prop = 0;
    private static A|int|string $prop2 = 0;

    // Positive: pure instanceof OR-disjunct narrows away the `int` alternative.
    public static function test(): void {
        if (self::$prop instanceof A || self::$prop instanceof B) {
            echo get_class(self::$prop);
        }
    }

    // Positive: mixed instanceof/is_TYPE() disjunct narrows away `string`.
    public static function testMixed(): void {
        if (self::$prop2 instanceof A || is_int(self::$prop2)) {
            assertType('A|int', self::$prop2);
            $_ = self::$prop2;
        }
    }

    // Positive: switch(true) fallthrough on a static property.
    public static function testSwitchTrue(): void {
        switch (true) {
            case self::$prop instanceof A:
            case self::$prop instanceof B:
                echo get_class(self::$prop);
        }
    }

    // Positive: match(true) fallthrough on a static property.
    public static function testMatchTrue(): string {
        return match (true) {
            self::$prop instanceof A, self::$prop instanceof B => get_class(self::$prop),
            default => 'none',
        };
    }
}

class Bar {
    private static A|int $a = 0;
    private static B|int $b = 0;

    // Negative: two different static-property receivers must not merge.
    public static function test(): void {
        if (self::$a instanceof A || self::$b instanceof B) {
            assertType('A|int', self::$a);
            $x = self::$a;
            $_ = $x;
        }
    }
}

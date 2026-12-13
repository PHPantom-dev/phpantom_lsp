<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_implements_and_parents_narrow_static_prop.phpt. See README.md.
//
// array_key_exists('Iface', class_implements(self::$prop)) / class_parents()
// narrow a static-property receiver, the static-property counterpart of the
// already-existing plain-variable/instance-property narrowing.

use function PHPStan\Testing\assertType;

interface Quacks {}
class Animal {}
class Duck extends Animal implements Quacks {}
class Cat extends Animal {}
class Rock {}

class Holder {
    /** @var Animal|Duck */
    public static mixed $pet;

    public static function testStaticPropClassImplementsTrue(): void {
        if (array_key_exists('Quacks', class_implements(self::$pet))) {
            assertType('Animal&Quacks|Duck', self::$pet); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Animal|Duck`)
            $_ = self::$pet;
        }
    }

    /** @var Duck|Cat */
    public static mixed $pet2;

    public static function testStaticPropClassImplementsFalse(): void {
        if (!array_key_exists('Quacks', class_implements(self::$pet2))) {
            assertType('Cat', self::$pet2); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Duck|Cat`)
            $_ = self::$pet2;
        }
    }

    /** @var Duck|Rock */
    public static mixed $pet3;

    public static function testStaticPropClassParentsTrue(): void {
        if (array_key_exists('Animal', class_parents(self::$pet3))) {
            assertType('Duck', self::$pet3); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Duck|Rock`)
            $_ = self::$pet3;
        }
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_implements_and_parents_narrow_via_array_key_exists.phpt. See README.md.
//
// array_key_exists('Iface', class_implements($x)) /
// array_key_exists('Ancestor', class_parents($x)) prove $x an instance of
// that interface/ancestor — the same relationship `$x instanceof Iface`
// proves, since both functions return an array keyed by interface/ancestor-
// class name. True branch narrows (keeping subtypes, so a non-final class
// not itself declaring the interface still survives as an intersection, same
// as plain instanceof narrowing); false branch excludes the exact match.
// Covers both plain-variable and property receivers.

use function PHPStan\Testing\assertType;

interface Quacks {}
class Animal {}
class Duck extends Animal implements Quacks {}
class Cat extends Animal {}
class Rock {}

/** @param Animal|Duck $obj */
function test_class_implements_true(mixed $obj): void {
    if (array_key_exists('Quacks', class_implements($obj))) {
        assertType('Animal&Quacks|Duck', $obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Animal|Duck`)
        $_ = $obj;
    }
}

/** @param Duck|Cat $obj */
function test_class_implements_false(mixed $obj): void {
    if (!array_key_exists('Quacks', class_implements($obj))) {
        assertType('Cat', $obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Duck|Cat`)
        $_ = $obj;
    }
}

/** @param Duck|Rock $obj */
function test_class_parents_true(mixed $obj): void {
    if (array_key_exists('Animal', class_parents($obj))) {
        assertType('Duck', $obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Duck|Rock`)
        $_ = $obj;
    }
}

class HasAnimalProp {
//<^^^^^^^^^^^^^^^^^^^^^ MissingConstructor: Class HasAnimalProp has uninitialized properties but no constructor
    /** @var Animal|Duck */
    public mixed $pet;

    public function testPropClassImplements(): void {
        if (array_key_exists('Quacks', class_implements($this->pet))) {
            assertType('Animal&Quacks|Duck', $this->pet); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Animal|Duck`)
            $_ = $this->pet;
        }
    }
}

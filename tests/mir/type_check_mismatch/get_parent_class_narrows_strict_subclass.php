<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_parent_class_narrows_strict_subclass.phpt. See README.md.
//
// get_parent_class($x) === 'ClassName' (or === ClassName::class) proves $x's
// class's immediate parent is exactly ClassName, so $x is a strict subclass
// instance of ClassName — the same relationship is_subclass_of() proves, and
// narrowed the same way (true branch narrows, false branch stays unchanged).
// Covers both plain-variable and property receivers.

use function PHPStan\Testing\assertType;

class Animal {}
class Dog extends Animal {}
class Cat extends Animal {}

/** @param Animal|Dog $obj */
function test_var_string_literal(mixed $obj): void {
    if (get_parent_class($obj) === 'Animal') {
        assertType('Dog', $obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Animal|Dog`)
        $_ = $obj;
    }
}

/** @param Animal|Dog $obj */
function test_var_class_const_reversed(mixed $obj): void {
    if (Animal::class === get_parent_class($obj)) {
        assertType('Dog', $obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Animal|Dog`)
        $_ = $obj;
    }
}

/** @param Animal $obj */
function test_false_branch_no_narrowing(Animal $obj): void {
    if (get_parent_class($obj) !== 'Animal') {
        assertType('Animal', $obj);
        $_ = $obj;
    }
}

class HasAnimalProp {
//<^^^^^^^^^^^^^^^^^^^^^ MissingConstructor: Class HasAnimalProp has uninitialized properties but no constructor
    /** @var Animal|Dog */
    public mixed $pet;

    public function testPropStringLiteral(): void {
        if (get_parent_class($this->pet) === 'Animal') {
            assertType('Dog', $this->pet); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Animal|Dog`)
            $_ = $this->pet;
        }
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_equal_narrows_enum_case_and_get_class_family.phpt. See README.md.
//
// Loose `==`/`!=` never narrowed an enum-case (`Status::Active`) or a
// `get_class()`/`get_debug_type()`/`get_parent_class()`/`$obj::class`
// comparison against `Foo::class` — only strict `===`/`!==` had these arms.
// Sound to reuse for loose comparison here (enum cases are singleton
// objects, and these functions always return plain strings), unlike a
// general bare-variable-vs-class-string-literal comparison, which stays
// unhandled.

namespace MirLooseEqualNarrowsEnumCaseAndGetClassFamily;

use function PHPStan\Testing\assertType;

enum Status {
    case Active;
    case Inactive;
}

function narrowsLooseEqualEnumCase(Status $x): void {
    if ($x == Status::Active) {
        assertType('Status::Active', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Status`)
        $_ = 1;
    }
}

function narrowsLooseNotEqualEnumCase(Status $x): void {
    if ($x != Status::Active) {
        assertType('Status::Inactive', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Status`)
        $_ = 1;
    }
}

class Animal {}
class Dog extends Animal {}
class Cat extends Animal {}

function narrowsLooseGetClassAgainstClassConst(Animal $a): void {
    if (get_class($a) == Dog::class) {
        assertType('Dog', $a);
        $_ = 1;
    }
}

function narrowsLooseGetDebugTypeAgainstClassConst(Animal $a): void {
    if (get_debug_type($a) == Dog::class) {
        assertType('Dog', $a);
        $_ = 1;
    }
}

final class Holder {
    public Animal $pet;

    public function narrowsLoosePropGetClass(): void {
        if (get_class($this->pet) == Dog::class) {
            assertType('Dog', $this->pet);
            $_ = 1;
        }
    }
}

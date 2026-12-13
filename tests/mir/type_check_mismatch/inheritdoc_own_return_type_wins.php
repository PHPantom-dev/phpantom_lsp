<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inheritdoc_own_return_type_wins.phpt. See README.md.
//
// FALSE POSITIVE reproducer. When a method has @inheritdoc AND its own
// @return type, the own type must win — the parent's type must not override
// it.

namespace MirInheritdocOwnReturnTypeWins;

use function PHPStan\Testing\assertType;

class Animal {}
class Dog extends Animal {}

abstract class AnimalFactory {
    /** @return Animal */
    abstract public function create(): mixed;
}

class DogFactory extends AnimalFactory {
    /**
     * @inheritdoc
     * @return Dog
     */
    public function create(): mixed {
        return new Dog();
    }
}

function test(DogFactory $f): void {
    $d = $f->create();
    assertType('Dog', $d);
    echo get_class($d);
}

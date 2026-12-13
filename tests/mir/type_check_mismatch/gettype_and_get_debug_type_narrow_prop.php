<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/gettype_and_get_debug_type_narrow_prop.phpt. See README.md.
//
// gettype($this->prop) === 'literal' and get_debug_type($this->prop) ===
// 'literal'/Foo::class narrow the property the same way the plain-variable
// receiver does.

use function PHPStan\Testing\assertType;

class Foo {}

class HasGettypeProp {
//<^^^^^^^^^^^^^^^^^^^^^^ MissingConstructor: Class HasGettypeProp has uninitialized properties but no constructor
    /** @var int|string */
    public mixed $x;

    public function testGettypeString(): void {
        if (gettype($this->x) === 'string') {
            assertType('string', $this->x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
            $_ = $this->x;
        }
    }

    public function testGettypeIntegerReversed(): void {
        if ('integer' === gettype($this->x)) {
            assertType('int', $this->x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
            $_ = $this->x;
        }
    }

    public function testGettypeNotString(): void {
        if (gettype($this->x) !== 'string') {
            assertType('int', $this->x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
            $_ = $this->x;
        }
    }
}

class HasGetDebugTypeProp {
//<^^^^^^^^^^^^^^^^^^^^^^^^^^^ MissingConstructor: Class HasGetDebugTypeProp has uninitialized properties but no constructor
    /** @var Foo|string */
    public mixed $x;

    public function testGetDebugTypeString(): void {
        if (get_debug_type($this->x) === 'string') {
            assertType('string', $this->x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|string`)
            $_ = $this->x;
        }
    }

    public function testGetDebugTypeClassLiteral(): void {
        if (get_debug_type($this->x) === 'Foo') {
            assertType('Foo', $this->x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|string`)
            $_ = $this->x;
        }
    }

    public function testGetDebugTypeClassConst(): void {
        if (get_debug_type($this->x) === Foo::class) {
            assertType('Foo', $this->x);
            $_ = $this->x;
        }
    }

    public function testGetDebugTypeClassConstReversed(): void {
        if (Foo::class === get_debug_type($this->x)) {
            assertType('Foo', $this->x);
            $_ = $this->x;
        }
    }
}

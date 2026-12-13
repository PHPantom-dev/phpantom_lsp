<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_class_narrows_property_receiver.phpt. See README.md.
//
// get_class($this->prop) === 'ClassName' / === Foo::class narrows the
// property, the property-receiver counterpart of get_class narrowing a plain
// variable — gettype()/get_debug_type()/get_parent_class() already had this
// via ScalarArgTarget, get_class() was the one left var-only.

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}

final class Holder {
    /** @var Foo|Bar */
    public $obj;

    public function narrowsStringLiteral(): void {
        if (get_class($this->obj) === 'Foo') {
            assertType('Foo', $this->obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
            $_ = 1;
        }
    }

    public function narrowsStringLiteralSymmetric(): void {
        if ('Foo' === get_class($this->obj)) {
            assertType('Foo', $this->obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
            $_ = 1;
        }
    }

    public function narrowsClassConst(): void {
        if (get_class($this->obj) === Foo::class) {
            assertType('Foo', $this->obj);
            $_ = 1;
        }
    }

    public function narrowsClassConstSymmetric(): void {
        if (Foo::class === get_class($this->obj)) {
            assertType('Foo', $this->obj);
            $_ = 1;
        }
    }

    public function narrowsLooseStringLiteral(): void {
        if (get_class($this->obj) == 'Foo') {
            assertType('Foo', $this->obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
            $_ = 1;
        }
    }

    public function narrowsLooseStringLiteralSymmetric(): void {
        if ('Foo' == get_class($this->obj)) {
            assertType('Foo', $this->obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
            $_ = 1;
        }
    }
}

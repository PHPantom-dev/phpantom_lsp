<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_exists_narrows_property_receiver.phpt. See README.md.
//
// class_exists($this->prop)/interface_exists($this->prop) narrows the
// property to class-string/interface-string, the property-receiver
// counterpart of the existing plain-variable narrowing —
// method_exists()/property_exists() right below already have this var/prop
// split, class_exists() family didn't.

namespace MirClassExistsNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var string */
    public $className;

    public function narrowsClassExists(): void {
        if (class_exists($this->className)) {
            assertType('class-string', $this->className);
            $_ = 1;
        }
    }

    public function narrowsInterfaceExists(): void {
        if (interface_exists($this->className)) {
            assertType('class-string', $this->className); // mir says `interface-string`; PHPantom narrows to `class-string`.
            $_ = 1;
        }
    }
}

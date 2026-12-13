<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_string_literal_narrows_property_receiver.phpt. See README.md.
//
// `$this->prop === Foo::class` (a plain class-string comparison, not an enum
// case) narrows the property, the property-receiver counterpart of the
// existing plain-variable narrow_var_to_class_string. Also covers the
// symmetric `Foo::class === $this->prop` form.

namespace MirClassStringLiteralNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}

final class Holder {
    /** @var class-string<Foo>|class-string<Bar> */
    public $cls;

    public function narrows(): void {
        if ($this->cls === Foo::class) {
            assertType('\'MirClassStringLiteralNarrowsPropertyReceiver\\\\Foo\'', $this->cls); // mir says `class-string<Foo>`; as PHPStan gives it.
            $_ = 1;
        }
    }

    public function narrowsSymmetric(): void {
        if (Foo::class === $this->cls) {
            assertType('\'MirClassStringLiteralNarrowsPropertyReceiver\\\\Foo\'', $this->cls); // mir says `class-string<Foo>`; as PHPStan gives it.
            $_ = 1;
        }
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_bool_comparison_narrows_property_receiver.phpt. See README.md.
//
// `$this->prop == true`/`== false` narrows the property to truthy/falsy, the
// property-receiver counterpart of narrow_var_loose_bool (which only handled
// a plain variable receiver).

namespace MirLooseBoolComparisonNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var int|string */
    public $value;

    public function narrowsLooseEqualTrue(): void {
        if ($this->value == true) {
            assertType('int<min, -1>|int<1, max>|non-falsy-string', $this->value); // mir says `int|non-falsy-string`.
            $_ = 1;
        }
    }

    public function narrowsLooseEqualFalse(): void {
        if ($this->value == false) {
            assertType('0|""|"0"', $this->value);
            $_ = 1;
        }
    }
}

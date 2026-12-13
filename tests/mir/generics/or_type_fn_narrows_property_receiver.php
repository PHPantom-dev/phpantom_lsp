<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/or_type_fn_narrows_property_receiver.phpt. See README.md.
//
// `is_int($this->prop) || is_string($this->prop)` narrows the property to
// int|string — the property-receiver counterpart of
// or_type_fn_narrows_to_union, which only wired the var-side
// narrow_type_fn_disjuncts into narrow_or_instanceof_true.

namespace MirOrTypeFnNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var int|string|bool */
    public $prop;

    public function narrows(): void {
        if (is_int($this->prop) || is_string($this->prop)) {
            assertType('int|string', $this->prop);
            $_ = 1;
        }
    }
}

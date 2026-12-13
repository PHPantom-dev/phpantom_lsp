<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/or_mixed_instanceof_and_type_fn_narrows_property_receiver.phpt. See README.md.
//
// Property-access counterpart of
// or_mixed_instanceof_and_type_fn_narrows_to_union — `$this->prop instanceof
// A || is_string($this->prop)` narrows the property to A|string. Pure-
// instanceof-OR and pure-type-fn-OR property narrowing both already existed;
// the mixed-kind combination didn't.

namespace MirOrMixedInstanceofAndTypeFnNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

class A {}

final class Holder {
    /** @var A|string|int */
    public $prop;

    public function narrows(): void {
        if ($this->prop instanceof A || is_string($this->prop)) {
            assertType('A|string', $this->prop);
            $_ = 1;
        }
    }
}

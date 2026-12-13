<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/or_type_fn_3way_narrows_property_receiver.phpt. See README.md.
//
// `is_int($this->prop) || is_string($this->prop) || is_float($this->prop)`
// (a 3-way+ OR-chain, parsed left-associatively as `(a || b) || c`) narrows
// the property — `single_leaf_disjunct_prop` didn't recurse into a nested
// `||`, unlike its var-side sibling `single_leaf_disjunct_var`.

namespace MirOrTypeFn3wayNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var int|string|float|bool */
    public $prop;

    public function narrows(): void {
        if (is_int($this->prop) || is_string($this->prop) || is_float($this->prop)) {
            assertType('int|string|float', $this->prop);
            $_ = 1;
        }
    }
}

final class TwoHolders {
    /** @var int|string */
    public $a;
    /** @var int|string */
    public $b;

    public function differentPropsDoNotMerge(): void {
        if (is_int($this->a) || is_string($this->b) || is_int($this->a)) {
            // Disjuncts reference two different properties — no single
            // property can be attributed the union, so nothing narrows.
            assertType('int|string', $this->a);
            $_ = 1;
        }
    }
}

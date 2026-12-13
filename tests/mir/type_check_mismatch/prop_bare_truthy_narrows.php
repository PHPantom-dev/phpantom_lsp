<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/prop_bare_truthy_narrows.phpt. See README.md.
//
// Bare truthy `if ($this->prop)` narrows the property, the property-receiver
// counterpart of the plain-variable truthy/falsy fallback —
// `narrow_prop_loose_bool` already existed for `==`/`!=` but was never wired
// into this catch-all arm.

namespace MirPropBareTruthyNarrows;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var bool */
    public $flag = false;

    public function narrowsTrue(): void {
        if ($this->flag) {
            assertType('true', $this->flag);
            $_ = 1;
        }
    }

    public function narrowsFalse(): void {
        if (!$this->flag) {
            assertType('false', $this->flag);
            $_ = 1;
        }
    }
}

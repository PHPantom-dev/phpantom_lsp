<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/empty_prop_narrows_truthy.phpt. See README.md.
//
// `empty($this->prop)` narrows the property, the property-receiver
// counterpart of `empty($var)` — the bare-variable arm already narrows by
// truthiness but the property-access arm was a no-op.

namespace MirEmptyPropNarrowsTruthy;

use function PHPStan\Testing\assertType;

class Box {
    public ?string $name = null;
}

function narrowsEmpty(Box $x): void {
    if (empty($x->name)) {
        assertType("''|'0'|null", $x->name);
        $_ = 1;
    }
}

function narrowsNotEmpty(Box $x): void {
    if (!empty($x->name)) {
        assertType('non-falsy-string', $x->name);
        $_ = 1;
    }
}

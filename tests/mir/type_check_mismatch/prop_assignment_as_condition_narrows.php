<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/prop_assignment_as_condition_narrows.phpt. See README.md.
//
// `if ($this->prop = expr)` narrows the property by the assigned value's
// truthiness, the property-access counterpart of the plain-variable
// assignment-as-condition case.

namespace MirPropAssignmentAsConditionNarrows;

use function PHPStan\Testing\assertType;

class Foo {}

final class Holder {
    public ?Foo $prop = null;

    public function narrowsTrue(): void {
        if ($this->prop = fetch()) {
            assertType('Foo', $this->prop);
            $_ = 1;
        }
    }
}

function fetch(): ?Foo {
    return null;
}

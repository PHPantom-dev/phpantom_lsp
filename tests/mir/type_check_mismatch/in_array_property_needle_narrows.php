<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_property_needle_narrows.phpt. See README.md.
//
// in_array()'s property-access counterpart: `in_array($this->prop, [...])`
// narrows the property receiver the same way a plain-variable needle already
// does, for both the true branch (intersect with the haystack) and the false
// branch (remove matched literals from a finite literal-union property
// type).

namespace MirInArrayPropertyNeedleNarrows;

use function PHPStan\Testing\assertType;

final class Request {
    /** @var string */
    public string $mode;

    /** @var "a"|"b"|"c"|"d" */
    public string $status;

    public function trueBranchNarrows(): void {
        if (in_array($this->mode, ['read', 'write', 'append'])) {
            assertType('"read"|"write"|"append"', $this->mode);
            $_ = 1;
        }
    }

    public function falseBranchRemovesLiterals(): void {
        if (!in_array($this->status, ['a', 'b'])) {
            assertType('"c"|"d"', $this->status);
            $_ = 1;
        }
    }
}

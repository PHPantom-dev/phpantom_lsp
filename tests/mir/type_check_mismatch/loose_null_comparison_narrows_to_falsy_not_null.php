<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_null_comparison_narrows_to_falsy_not_null.phpt. See README.md.
//
// `$x == null` narrows to falsy (null/0/0.0/""/[]), not just null — PHP
// loose-null equality is also true for those, so collapsing to `TNull` would
// be unsound. `!= null` still narrows to non-null exactly like the strict
// `!== null` form. Property receivers get the same treatment as plain
// variables.

namespace MirLooseNullComparisonNarrowsToFalsyNotNull;

use function PHPStan\Testing\assertType;

function test_loose_equal_null_narrows_to_falsy(int|null $x): void {
    if ($x == null) {
        assertType('0|null', $x);
        $_ = $x;
    }
}

function test_loose_not_equal_null_narrows_to_non_null(int|null $x): void {
    if ($x != null) {
        assertType('int<min, -1>|int<1, max>', $x); // mir says `int`.
        $_ = $x;
    }
}

final class Holder {
    public int|null $value;

    public function narrowsLooseEqualNull(): void {
        if ($this->value == null) {
            assertType('0|null', $this->value);
            $_ = 1;
        }
    }

    public function narrowsLooseNotEqualNull(): void {
        if ($this->value != null) {
            assertType('int<min, -1>|int<1, max>', $this->value); // mir says `int`.
            $_ = 1;
        }
    }
}

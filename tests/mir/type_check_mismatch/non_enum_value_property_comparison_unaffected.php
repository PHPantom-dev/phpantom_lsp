<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/non_enum_value_property_comparison_unaffected.phpt. See README.md.
//
// Regression guard: a plain (non-enum) object with its own `value` property
// compared against a string literal must not be mistaken for the backed-enum
// `->value` idiom — the receiver's type is left completely alone.

namespace MirNonEnumValuePropertyComparisonUnaffected;

use function PHPStan\Testing\assertType;

final class Money {
    public $value = 'USD';
}

function notAnEnum(Money $m): void {
    if ($m->value === 'USD') {
        assertType('Money', $m);
        $_ = 1;
    }
}

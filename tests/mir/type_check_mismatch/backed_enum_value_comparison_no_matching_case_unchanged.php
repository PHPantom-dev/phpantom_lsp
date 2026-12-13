<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/backed_enum_value_comparison_no_matching_case_unchanged.phpt. See README.md.
//
// A literal that doesn't match any case's backing value (an impossible
// comparison) is left alone rather than narrowed to something incorrect —
// the type stays the full enum union in both branches.

namespace MirBackedEnumValueComparisonNoMatchingCaseUnchanged;

use function PHPStan\Testing\assertType;

enum Suit: string {
    case Hearts = 'H';
    case Spades = 'S';
}

function noMatch(Suit $s): void {
    if ($s->value === 'X') {
        assertType('never', $s); // mir says `Suit`; no case has the value `'X'`, so the branch cannot be reached.
        $_ = 1;
    } else {
        assertType('Suit', $s);
        $_ = 1;
    }
}

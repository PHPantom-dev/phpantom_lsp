<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/backed_enum_value_comparison_narrows_case.phpt. See README.md.
//
// `$enum->value === 'literal'` narrows $enum to the specific case whose
// backing value equals the literal (and excludes that case on the false
// branch) — sound because PHP requires distinct backing values across a
// backed enum's cases, so the value uniquely identifies the case.

namespace MirBackedEnumValueComparisonNarrowsCase;

use function PHPStan\Testing\assertType;

enum Suit: string {
    case Hearts = 'H';
    case Spades = 'S';
    case Clubs = 'C';
}

function trueBranchNarrows(Suit $s): void {
    if ($s->value === 'H') {
        assertType('Suit::Hearts', $s);
        $_ = 1;
    }
}

function falseBranchExcludes(Suit $s): void {
    if ($s->value === 'H') {
        return;
    }
    assertType('Suit::Spades|Suit::Clubs', $s);
    $_ = 1;
}

function notIdenticalTrueBranchExcludes(Suit $s): void {
    if ($s->value !== 'H') {
        assertType('Suit::Spades|Suit::Clubs', $s);
        $_ = 1;
    }
}

function notIdenticalFalseBranchNarrows(Suit $s): void {
    if ($s->value !== 'H') {
        return;
    }
    assertType('Suit::Hearts', $s);
    $_ = 1;
}

function reversedOperandsNarrows(Suit $s): void {
    if ('H' === $s->value) {
        assertType('Suit::Hearts', $s);
        $_ = 1;
    }
}

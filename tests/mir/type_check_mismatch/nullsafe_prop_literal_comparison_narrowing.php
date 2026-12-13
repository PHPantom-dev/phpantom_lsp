<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/nullsafe_prop_literal_comparison_narrowing.phpt. See README.md.
//
// `$x?->prop` (nullsafe) must narrow the same way `$x->prop` already does
// across the literal-comparison arms — bool/string/int/enum-case comparisons
// only tried the plain `->` extractor, so a nullsafe receiver silently
// skipped narrowing entirely, unlike the null/instanceof arms which already
// handle both operator forms.

namespace MirNullsafePropLiteralComparisonNarrowing;

use function PHPStan\Testing\assertType;

enum Status {
    case Active;
    case Done;
}

class Box {
    public ?string $tag = null;
    public ?bool $flag = null;
    public ?int $count = null;
    public ?Status $state = null;
}

function stringLiteral(?Box $x): void {
    if ($x?->tag === 'active') {
        assertType("'active'", $x->tag);
        $_ = 1;
    }
}

function intLiteral(?Box $x): void {
    if ($x?->count === 5) {
        assertType('5', $x->count);
        $_ = 1;
    }
}

function boolLiteral(?Box $x): void {
    if ($x?->flag === true) {
        assertType('true', $x->flag);
        $_ = 1;
    }
}

function enumCase(?Box $x): void {
    if ($x?->state === Status::Active) {
        assertType('Status::Active', $x->state);
        $_ = 1;
    }
}

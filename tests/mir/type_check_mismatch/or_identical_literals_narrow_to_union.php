<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/or_identical_literals_narrow_to_union.phpt. See README.md.
//
// A disjunction of identity comparisons against literals narrows the subject
// to the union of those literals.

namespace MirOrIdenticalLiteralsNarrowToUnion;

use function PHPStan\Testing\assertType;

function strings(string $x): void {
    if ($x === 'a' || $x === 'b') {
        assertType("'a'|'b'", $x);
        $_ = $x;
    } else {
        assertType('string', $x);
        $_ = $x;
    }
}

function ints(int $x): void {
    if ($x === 1 || 2 === $x || $x === 3) {
        assertType('1|2|3', $x);
        $_ = $x;
    }
}

function from_mixed(mixed $x): void {
    if ($x === 'a' || $x === 1) {
        assertType("'a'|1", $x);
        $_ = $x;
    }
}

function guard_clause(string $x): void {
    if (!($x === 'a' || $x === 'b')) {
        return;
    }
    assertType("'a'|'b'", $x);
    $_ = $x;
}

function negated_guard_clause(string $x): void {
    if ($x !== 'a' && $x !== 'b') {
        return;
    }
    assertType("'a'|'b'", $x);
    $_ = $x;
}

function different_subjects(string $x, string $y): void {
    if ($x === 'a' || $y === 'b') {
        assertType('string', $x);
        $_ = $x;
        assertType('string', $y);
        $_ = $y;
    }
}

function with_null(?string $x): void {
    if ($x === 'a' || $x === null) {
        assertType("'a'|null", $x);
        $_ = $x;
    }
}

function non_comparison_disjunct(?string $x, bool $flag): void {
    if ($x === 'a' || $flag) {
        assertType('string|null', $x);
        $_ = $x;
    }
}

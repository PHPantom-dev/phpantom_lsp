<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/guarded_def_condition_forms.phpt. See README.md.
//
// A variable assigned under `!empty($g)`, `isset($g)` or `$g !== null` is
// defined wherever the same condition holds again; weaker or unrelated
// conditions keep it possibly undefined.

namespace MirGuardedDefConditionForms;

use function PHPStan\Testing\assertType;

function compute(): int { return 1; }

function notEmptyGuard(?string $g): void {
    if (!empty($g)) { $x = compute(); }
    if (!empty($g)) {
        assertType('int', $x);
        echo $x;
    }
}

function issetGuard(?string $g): void {
    if (isset($g)) { $x = compute(); }
    if (isset($g)) {
        assertType('int', $x);
        echo $x;
    }
}

function notNullGuard(?string $g): void {
    if ($g !== null) { $x = compute(); }
    if ($g !== null) {
        assertType('int', $x);
        echo $x;
    }
}

function nullOnLeftAndParens(?string $g): void {
    if ((null !== $g)) { $x = compute(); }
    if ($g !== null && $x > 0) {
        assertType('int<1, max>', $x); // mir says `int`.
        echo $x;
    }
}

function doubleNegation(?string $g): void {
    if (!empty($g)) { $x = compute(); }
    if (!(empty($g))) {
        assertType('int', $x);
        echo $x;
    }
}

function mixedForms(?string $g): void {
    if ($g !== null) { $x = compute(); }
    if (isset($g)) {
        assertType('int', $x);
        echo $x;
    }
}

function truthyImpliesNotNull(?string $g): void {
    if ($g !== null) { $x = compute(); }
    if (!empty($g)) {
        assertType('int', $x);
        echo $x;
    }
}

function notNullDoesNotImplyTruthy(?string $g): void {
    if (!empty($g)) { $x = compute(); }
    if ($g !== null) { echo $x; }
}

function oppositePolarity(?string $g): void {
    if (!empty($g)) { $x = compute(); }
    if (empty($g)) { echo $x; }
}

function identicalNullBranch(?string $g): void {
    if ($g !== null) { $x = compute(); }
    if ($g === null) { echo $x; }
}

function otherVariable(?string $g, ?string $h): void {
    if (!empty($g)) { $x = compute(); }
    if (!empty($h)) { echo $x; }
}

function guardReassigned(?string $g): void {
    if (!empty($g)) { $x = compute(); }
    $g = rand(0, 1) ? 'a' : null;
    if (!empty($g)) { echo $x; }
}

function guardReassignedInBranch(?string $g): void {
    if (isset($g)) {
        $g = rand(0, 1) ? 'a' : null;
        $x = compute();
    }
    if (isset($g)) { echo $x; }
}

function withElseBranch(?string $g): void {
    if (!empty($g)) { $x = compute(); } else { echo 'no'; }
    if (!empty($g)) { echo $x; }
}

function assignmentInCondition(): void {
    if (($g = rand(0, 1) ? 'a' : null) !== null) { $x = compute(); }
    if (($g = rand(0, 1) ? 'a' : null) !== null) { echo $x; }
}

function multiIssetIsNotAGuard(?string $g, ?string $h): void {
    if (isset($g, $h)) { $x = compute(); }
    if (isset($g, $h)) { echo $x; }
}

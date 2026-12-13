<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/guarded_def_same_condition.phpt. See README.md.
//
// A variable assigned under `if ($flag)` is defined wherever `$flag` is
// truthy again, even when the defining branch rewrites `$flag`; the guard
// being rewritten elsewhere or a different guard keeps it possibly
// undefined.

namespace MirGuardedDefSameCondition;

use function PHPStan\Testing\assertType;

function compute(): int { return 1; }

function andChain(bool $flag): void {
    if ($flag) { $x = compute(); }
    if ($flag && $x > 0) {
        assertType('int<1, max>', $x); // mir says `int`.
        echo $x;
    }
}

function secondIf(bool $flag): void {
    if ($flag) { $x = compute(); }
    if ($flag) {
        assertType('int', $x);
        echo $x;
    }
}

function parenthesizedGuard(bool $flag): void {
    if (($flag)) { $x = compute(); }
    if ($flag && $x > 0) { echo $x; }
}

function guardReassigned(bool $flag): void {
    if ($flag) { $x = compute(); }
    $flag = (bool) rand(0, 1);
    if ($flag && $x > 0) { echo $x; }
}

function guardReassignedInDefiningBranch(bool $flag): void {
    if ($flag) {
        $flag = (bool) rand(0, 1);
        $x = compute();
    }
    if ($flag && $x > 0) { echo $x; }
}

function guardReassignedInElseBranch(bool $flag): void {
    if ($flag) {
        $x = compute();
    } else {
        $flag = (bool) rand(0, 1);
    }
    if ($flag && $x > 0) { echo $x; }
}

function otherGuard(bool $flag, bool $other): void {
    if ($flag) { $x = compute(); }
    if ($other && $x > 0) { echo $x; }
}

function variableReassigned(bool $flag): void {
    if ($flag) { $x = compute(); }
    unset($x);
    if ($flag) { echo $x; }
}

function withElseBranch(bool $flag): void {
    if ($flag) { $x = compute(); } else { echo 'no'; }
    if ($flag && $x > 0) { echo $x; }
}

function negatedGuard(bool $flag): void {
    if ($flag) { $x = compute(); }
    if (!$flag && $x > 0) { echo $x; }
}

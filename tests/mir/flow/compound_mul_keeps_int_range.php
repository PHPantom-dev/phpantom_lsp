<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/compound_mul_keeps_int_range.phpt. See README.md.
//
// `*=` keeps the int range like `+=`/`-=`, so a range-typed property or
// return accepts the result and literal operands fold.

namespace MirCompoundMulKeepsIntRange;

use function PHPStan\Testing\assertType;

class Delay {
    /** @var positive-int */
    public int $seconds = 1;

    public function grow(): void {
        $next = $this->seconds;
        $next *= 2;
        $this->seconds = $next;
    }
}

/** @return positive-int */
function double(): int {
    $n = 4;
    $n *= 2;
    return $n;
}

function literals(): void {
    $m = 3;
    $m *= 2;
    assertType('6', $m);
    $_ = $m;
}

/** @param positive-int $n */
function ranged(int $n): void {
    $n *= 3;
    assertType('int<3, max>', $n);
    $_ = $n;
}

function unknownOperand(int $a, int $b): void {
    $a *= $b;
    assertType('int', $a);
    $_ = $a;
}

function floatOperand(): void {
    $x = 2;
    $x *= 1.5;
    assertType('3.0', $x); // mir says `float`.
    $_ = $x;
}

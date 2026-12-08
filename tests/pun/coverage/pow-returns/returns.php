<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/pow-returns/returns.php. See README.md.

declare(strict_types=1);

namespace PowReturns;

function backoffMinutes(int $attempts): int
{
    return max(1, (int) pow(2, $attempts - 1));
}

function types(int $int, float $float, int|float $number): void
{
    assertType('(float|int)', pow(2, $int));
    assertType('(float|int)', pow($int, 2));
    assertType('float', pow(2.0, $int));
    assertType('float', pow($float, $float));
    assertType('(float|int)', pow($number, 2));
    assertType('8', pow(2, 3));
    assertType('0.5', pow(2, -1));
    assertType('1.4142135623730951', pow(2.0, 0.5));
}

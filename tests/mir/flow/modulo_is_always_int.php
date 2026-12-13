<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/modulo_is_always_int.phpt. See README.md.
//
// `%` casts both operands to int, so its result is `int` for numeric-string
// and float operands too, and passes to an int parameter without a float
// cast.

namespace MirModuloIsAlwaysInt;

use function PHPStan\Testing\assertType;

/** @param array<int, string> $map */
function fromString(string $number, array $map): string {
    return $map[$number % 23] ?? '';
}

function fromFloat(float $f, int $i): void {
    $a = $f % 2;
    assertType('int', $a);
    $b = $i % $f;
    assertType('int', $b);
    $c = $i;
    $c %= 1.5;
    assertType('int', $c);
    echo $a + $b + $c;
}

function takesInt(int $n): void { echo $n; }
takesInt(((string) rand()) % 7);

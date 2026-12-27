<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/strlen/flow.php. See README.md.

namespace StrlenReturns;


function flow(bool $choice): void
{
    $length = strlen($choice ? 'x' : 'yyy');
    assertType('1|3', $length);
    assertType('int<1, 10>', rand($length, 10));
    if (strlen('abc') === 3) {
        echo 'exact';
    }
    $str = $choice ? 'aa' : 'bbb';
    assertType('2|3', strlen($str)); // PHPStan says `int<2, 3>`; the same values
}

/** @param never $value */
function bottom($value): void
{
    assertType('never', strlen($value)); // PHPStan says `int<1, max>`; a `never` argument means the call is never reached
}

function callables(): void
{
    assertType('3', ('strlen')('abc'));
    assertType('3', ((\strlen(...)))('abc')); // SKIP: a first-class callable called through nested parentheses is not evaluated on its arguments
    $name = 'strlen';
    assertType('3', $name('abc')); // PHPStan says `int<0, max>`; PHPantom is more precise here
    $firstClass = \strlen(...);
    assertType('3', $firstClass('abc')); // PHPStan says `int<0, max>`; PHPantom is more precise here
    $closure = \Closure::fromCallable('strlen');
    assertType('3', $closure('abc')); // PHPStan says `int<0, max>`; PHPantom is more precise here
    assertType('int<0, max>', (\Closure::fromCallable('strlen'))('abc'));
    assertType('3', (<<<'FN'
strlen
FN)('abc'));
    assertType('3', (<<<FN
strlen
FN)('abc'));
    $suffix = 'len';
    assertType('3', (<<<FN
str{$suffix}
FN)('abc')); // PHPStan says `int<0, max>`; PHPantom is more precise here
    assertType('3', ('str' . 'len')('abc')); // PHPStan says `int<0, max>`; PHPantom is more precise here
}

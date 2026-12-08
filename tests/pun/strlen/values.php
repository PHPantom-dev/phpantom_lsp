<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/strlen/values.php. See README.md.

namespace StrlenReturns;


function values(): void
{
    assertType('3', strlen('abc'));
    assertType('0', strlen(''));
    assertType('6', strlen("é😀"));
    assertType('3', strlen("\xff\x00\x80")); // SKIP: a double-quoted string's escapes are not decoded
    assertType('3', strlen(string: "\xffé")); // SKIP: named arguments to a built-in stop it being evaluated
    assertType('1', strlen(true));
    assertType('0', strlen(false));
    assertType('0', strlen(null));
    assertType('3', strlen(123));
    assertType('4', strlen(-123));
    assertType('20', strlen(PHP_INT_MIN)); // SKIP: `PHP_INT_MIN` is not converted to a string; PHPStan says `11|20`
    assertType('1', strlen(1.0));
    assertType('4', strlen(1.23));
    assertType('1', strlen(0.0)); // SKIP: `0.0` and `-0.0` are not told apart
    assertType('2', strlen(-0.0)); // SKIP: `0.0` and `-0.0` are not told apart
    assertType('7', strlen(1.0e20));
    assertType('6', strlen(1.0e-5));
    assertType('15', strlen(1.2345678901234567));
    assertType('3', strlen(INF)); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('4', strlen(-INF)); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('3', strlen(NAN)); // SKIP: `INF` and `NAN` are not converted to strings
    assertType('8', strlen(\stdClass::class));
    $bytes = "\xff\xfe";
    $length = strlen($bytes);
    assertType('2', $length); // SKIP: a double-quoted string's escapes are not decoded
    assertType('1', strlen(strlen('abc')));
}

function named(): void
{
    assertType('5', strlen(string: 'named')); // SKIP: named arguments to a built-in stop it being evaluated
    assertType('int<0, max>', strlen(...['string' => 'unpacked']));
    assertType('5', strlen(string: 'first', extra: 1)); // SKIP: named arguments to a built-in stop it being evaluated
    assertType('9', strlen(extra: 1, string: 'reordered')); // SKIP: named arguments to a built-in stop it being evaluated
    strlen();
}

/**
 * @param 0.0|-0.0 $positiveFirst
 * @param -0.0|0.0 $negativeFirst
 * @param 1.23|2.0 $finite
 * @param 1.23|float $broad
 */
function floatUnions($positiveFirst, $negativeFirst, $finite, $broad): void
{
    assertType('1|2', strlen($positiveFirst)); // PHPStan says `int<1, 2>`; the same values
    assertType('1|2', strlen($negativeFirst)); // PHPStan says `int<1, 2>`; the same values
    assertType('1|4', strlen($finite));
    assertType('int<1, max>', strlen($broad));
}

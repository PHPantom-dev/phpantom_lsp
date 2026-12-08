<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/strlen/templates.php. See README.md.

namespace StrlenReturns;


/**
 * @template I of 123
 * @template R of int<100, 999>
 * @template S of 'abc'
 * @template U of 'a'|'ccc'
 * @template B of true
 * @template F of 1.23
 * @template N of non-empty-string
 * @template T of string
 * @param I $int
 * @param R $range
 * @param S $string
 * @param U $union
 * @param B $bool
 * @param F $float
 * @param N $nonempty
 * @param T $unknown
 */
function templates($int, $range, $string, $union, $bool, $float, $nonempty, $unknown): void
{
    assertType('3', strlen($int));
    assertType('int<1, max>', strlen($range));
    assertType('3', strlen($string));
    assertType('1|3', strlen($union));
    assertType('1', strlen($bool)); // PHPStan says `int<0, 1>`; PHPantom is more precise here: `true` is `'1'` as a string
    assertType('4', strlen($float)); // PHPStan says `int<0, max>`; PHPantom is more precise here: `1.23` is four characters
    assertType('int<1, max>', strlen($nonempty));
    assertType('int<0, max>', strlen($unknown));
}

/**
 * @template S of 'abc'
 * @template T of S
 * @template I of 123
 * @template J of I
 * @param T $string
 * @param J $int
 */
function nestedTemplates($string, $int): void
{
    assertType('3', strlen($string)); // PHPStan says `int<0, max>`; PHPantom is more precise here: the template's bound is `'abc'`
    assertType('3', strlen($int)); // PHPStan says `int<1, max>`; PHPantom is more precise here: the template's bound is `123`
}

/**
 * @template F of float
 * @template C of class-string
 * @template B of false
 * @template N of null
 * @template S of non-empty-string
 * @template T of S
 * @param F $float
 * @param C $class
 * @param B $bool
 * @param N $null
 * @param T $nestedNonempty
 */
function templateQueries($float, $class, $bool, $null, $nestedNonempty): void
{
    assertType('int<1, max>', strlen($float));
    assertType('int<1, max>', strlen($class)); // PHPStan says `int<0, max>`; PHPantom is more precise here: a class name is never empty
    assertType('0', strlen($bool)); // PHPStan says `int<0, 1>`; PHPantom is more precise here: `false` is the empty string
    assertType('0', strlen($null));
    assertType('int<1, max>', strlen($nestedNonempty));
}

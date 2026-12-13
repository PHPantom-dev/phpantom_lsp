<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_literal_subject.phpt. See README.md.
//
// `@return (T is 'a' ? A : B)` and `($p is 5 ? A : B)` pick a branch from a
// literal argument; a broader or ambiguous argument keeps both.

namespace MirConditionalReturnLiteralSubject;

use function PHPStan\Testing\assertType;

class A {}
class B {}

/**
 * @template T of string
 * @param T $t
 * @return (T is 'a' ? A : B)
 */
function byTemplate(string $t) { return new A(); }

/** @return ($kind is 'a' ? A : B) */
function byParam(string $kind) { return new A(); }

/** @return ($n is 5 ? A : B) */
function byInt(int|string $n) { return new A(); }

function test(string $s, string|int $mixedLit): void {
    $a = byTemplate('a');
    assertType('A', $a);
    $b = byTemplate('b');
    assertType('B', $b);
    $c = byParam('a');
    assertType('A', $c);
    $d = byParam('z');
    assertType('B', $d);
    $e = byInt(5);
    assertType('A', $e);
    $f = byInt(6);
    assertType('B', $f);
    $g = byInt('5');
    assertType('B', $g);
    $h = byParam($s);
    assertType('A|B', $h);
    $i = byParam(rand() ? 'a' : 'b');
    assertType('A|B', $i);
    $j = byInt($mixedLit);
    assertType('A|B', $j);
}

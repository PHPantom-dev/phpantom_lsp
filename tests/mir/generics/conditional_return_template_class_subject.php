<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_template_class_subject.phpt. See README.md.
//
// `@return (T is Dog ? int : string)` resolves from the argument type bound
// to the template, including inside a union.

namespace MirConditionalReturnTemplateClassSubject;

use function PHPStan\Testing\assertType;

class Animal {}
class Dog extends Animal {}
class Cat extends Animal {}

/**
 * @template T of Animal
 * @param T $a
 * @return (T is Dog ? int : string)
 */
function legs(Animal $a) { return 4; }

/**
 * @template T of Animal
 * @param T $a
 * @return (T is Dog ? int : string)|null
 */
function legsOrNull(Animal $a) { return null; }

function test(): void {
    $a = legs(new Dog());
    assertType('int', $a);
    $b = legs(new Cat());
    assertType('string', $b);
    $c = legsOrNull(new Dog());
    assertType('int|null', $c);
    $d = legsOrNull(new Cat());
    assertType('string|null', $d);
    $_ = 1;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_template_parenthesized_union.phpt. See README.md.
//
// A union of parenthesized types (`(T is Dog ? int : string)|(null)`) is
// split as a union instead of being read as one conditional.

namespace MirConditionalReturnTemplateParenthesizedUnion;

use function PHPStan\Testing\assertType;

class Animal {}
class Dog extends Animal {}

/**
 * @template T of Animal
 * @param T $a
 * @return (T is Dog ? int : string)|(null)
 */
function legs(Animal $a) { return null; }

function test(): void {
    $a = legs(new Dog());
    assertType('int|null', $a);
    echo "x$a";
    $_ = 1;
}

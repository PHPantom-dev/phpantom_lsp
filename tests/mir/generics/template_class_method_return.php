<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_class_method_return.phpt. See README.md.
//
// G1: a generic class Box<T> with a get() method returns T as the concrete
// type when the class was constructed with a known argument, so @mir-check
// can verify the result type.

namespace MirTemplateClassMethodReturn;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class Box {
    /** @param T $value */
    public function __construct(private $value) {}

    /** @return T */
    public function get() { return $this->value; }
}

$strBox = new Box("hello");
$v1 = $strBox->get();
assertType('string', $v1);

$intBox = new Box(42);
$v2 = $intBox->get();
assertType('int', $v2); // mir says `42`; the literal widens in the constructor's binding, as PHPStan widens it.

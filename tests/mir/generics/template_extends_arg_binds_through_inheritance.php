<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_extends_arg_binds_through_inheritance.phpt. See README.md.
//
// `@template-extends Base<U>` type args referencing the subclass's own
// template param must be stored as template params, not namespace-qualified
// into a phantom `NS\U` class — otherwise a `Base` method's `@return T`
// can't chase T -> U -> the receiver's concrete binding and leaks the raw
// template atom.

namespace NS;

use function PHPStan\Testing\assertType;

/** @template T */
class Base {
    /** @return T|null */
    public function first() { return null; }
}

/**
 * @template U
 * @template-extends Base<U>
 */
class Child extends Base {}

class Thing {}

class Holder {
    /** @return Child<Thing> */
    public function child(): Child { return new Child(); }
}

$h = new Holder();
$c = $h->child();
assertType('NS\\Child<NS\\Thing>', $c);
$x = $c->first();
assertType('NS\\Thing|null', $x);

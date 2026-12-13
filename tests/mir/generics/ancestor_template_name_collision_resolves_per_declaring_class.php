<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/ancestor_template_name_collision_resolves_per_declaring_class.phpt. See README.md.
//
// A class that extends a generic parent and implements a generic interface
// which both name their template `T` resolves an inherited method against
// the declaring ancestor's own type argument, not whichever ancestor bound
// `T` first.

namespace MirAncestorTemplateNameCollisionResolvesPerDeclaringClass;

use function PHPStan\Testing\assertType;
use Exception;

class A {}
class B {}

/** @template T */
class Base {
    /** @return T */
    public function get() { throw new Exception(); }

    /** @param T $v */
    public function set($v): void {}
}

/** @template T */
interface Contract {
    /** @return T */
    public function fetch();
}

/**
 * @extends Base<A>
 * @implements Contract<B>
 */
class Impl extends Base implements Contract {
    public function fetch() { return new B(); }
}

/**
 * @extends Base<A>
 * @implements Contract<B>
 */
class ImplDoc extends Base implements Contract {
    /** {@inheritDoc} */
    public function get() { return new A(); }

    /** {@inheritDoc} */
    public function fetch() { return new B(); }
}

$i = new Impl();
$fromParent = $i->get();
assertType('A', $fromParent);
$fromInterface = $i->fetch();
assertType('B', $fromInterface);
$i->set(new A());
$i->set(new B());

$d = new ImplDoc();
$docParent = $d->get();
assertType('A', $docParent);
$docInterface = $d->fetch();
assertType('B', $docInterface);

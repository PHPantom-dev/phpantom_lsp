<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/static_in_generic_return_resolves.phpt. See README.md.
//
// `@return B<static>` on a template-free method: the outer class name is
// namespace-qualified at collection time (previously left relative unless
// the method declared its own @template), and the nested `static` resolves
// to the called subclass, so chained calls keep their template bindings
// instead of degrading to mixed.

namespace NS;

use function PHPStan\Testing\assertType;

/** @template T */
class B {
    /** @return T|null */
    public function first() { return null; }
}

class M {
    /** @return B<static> */
    public function q(): B { return new B(); }
}

class C extends M {}

$c = new C();
$q = $c->q();
assertType('NS\\B<NS\\C>', $q);
$first = $q->first();
assertType('NS\\C|null', $first);

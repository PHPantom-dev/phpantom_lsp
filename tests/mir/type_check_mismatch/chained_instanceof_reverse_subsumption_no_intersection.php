<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/chained_instanceof_reverse_subsumption_no_intersection.phpt. See README.md.
//
// Narrowing an interface-typed value by an instanceof check for one of its
// own implementors replaces (subsumes) rather than forming a redundant
// Interface&Impl intersection

namespace MirChainedInstanceofReverseSubsumptionNoIntersection;

use function PHPStan\Testing\assertType;

interface Foo {}
class Impl implements Foo {}

function f(Foo $x): void {
    if ($x instanceof Impl) {
        assertType('Impl', $x);
        echo get_class($x);
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/nested_static_return_on_intersection_keeps_intersection.phpt. See README.md.
//
// `static` nested in a return (`list<static>`) called on an `A&B` receiver
// is the whole intersection

namespace MirNestedStaticReturnOnIntersectionKeepsIntersection;

use function PHPStan\Testing\assertType;

interface Pool {}
interface Tree {
    /** @return list<static> */
    public function children(): array;
}

function f(Pool $p): void {
    if ($p instanceof Tree) {
        $c = $p->children();
        assertType('list<Pool&Tree>', $c);
        echo count($c);
    }
}

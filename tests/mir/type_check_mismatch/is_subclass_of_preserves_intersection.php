<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_subclass_of_preserves_intersection.phpt. See README.md.
//
// `is_subclass_of($x, 'Animal')` on a union that includes an intersection
// member (`(Foo&Dog)|Cat`) must not silently drop that member — before this
// fix `narrow_strict_subclass_of` had no `TIntersection` arm at all, so it
// fell through the catch-all and vanished from the narrowed union entirely,
// same soundness bug the `instanceof` sibling already had fixed.

use function PHPStan\Testing\assertType;

interface Foo {}
class Animal {}
class Dog extends Animal {}
class Cat extends Animal {}

/** @param (Foo&Dog)|Cat $x */
function alreadyProvenSubclassIsKept($x): void {
    if (is_subclass_of($x, 'Animal')) {
        assertType('(Foo&Dog)|Cat', $x);
        $_ = 1;
    }
}

interface Bar {}

/** @param (Foo&Bar)|Cat $x */
function unrelatedIntersectionGetsExtended($x): void {
    if (is_subclass_of($x, 'Animal')) {
        assertType('(Foo&Bar&Animal)|Cat', $x);
        $_ = 1;
    }
}

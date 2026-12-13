<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/instanceof_intersection_projects_type_params.phpt. See README.md.
//
// `instanceof` narrowing on a `TIntersection` atom (e.g. `Box<int>&Quacks`,
// formed by an earlier unrelated instanceof check) projects a generic part's
// own type params onto the new subclass, mirroring the non-intersection case
// — previously it always appended a raw, empty-type-params atom to the
// intersection.

namespace MirInstanceofIntersectionProjectsTypeParams;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class Box {
    /** @var T */
    private $value;

    /** @param T $value */
    public function __construct($value) {
        $this->value = $value;
    }
}

class SubBox extends Box {}
interface Quacks {}

/** @param Box<int> $x */
function narrowsIntersection($x): void {
    if ($x instanceof Quacks) {
        if ($x instanceof SubBox) {
            assertType('Quacks&SubBox', $x); // SKIP `instanceof` drops part of a subject an earlier check narrowed (PHPantom gives `SubBox`; mir says `Box<int>&Quacks&SubBox<int>`, but `SubBox` declares no template)
            $_ = $x;
        }
    }
}

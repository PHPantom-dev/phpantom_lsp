<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/instanceof_union_absorbs_redundant_intersection.phpt. See README.md.

namespace MirInstanceofUnionAbsorbsRedundantIntersection;

use function PHPStan\Testing\assertType;

class R { public function r(): void {} }
interface I {}

function f(R|I $c): void {
    if ($c instanceof R) {
        assertType('R', $c); // SKIP A union keeps a member that another already covers (PHPantom gives `R|R&I`)
        echo 1;
    }
}

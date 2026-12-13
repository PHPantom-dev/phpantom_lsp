<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/chained_instanceof_and_unrelated_interfaces_intersects.phpt. See README.md.
//
// `$x instanceof A && $x instanceof B` for two unrelated interfaces narrows
// to the intersection A&B, not just B — the second instanceof used to wipe
// out the first's narrowing entirely

namespace MirChainedInstanceofAndUnrelatedInterfacesIntersects;

use function PHPStan\Testing\assertType;

interface A {}
interface B {}

function f(object $x): void {
    if ($x instanceof A && $x instanceof B) {
        assertType('A&B', $x);
        echo get_class($x);
    }
}

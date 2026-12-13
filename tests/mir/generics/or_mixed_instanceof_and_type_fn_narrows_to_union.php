<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/or_mixed_instanceof_and_type_fn_narrows_to_union.phpt. See README.md.
//
// `$x instanceof A || is_string($x)` in an if-condition's true branch must
// narrow $x to A|string — a MIX of instanceof and is_TYPE() disjuncts that
// neither the pure-instanceof-OR nor the pure-type-fn-OR narrowing handles
// alone, since each requires every disjunct to be its own single kind.

namespace MirOrMixedInstanceofAndTypeFnNarrowsToUnion;

use function PHPStan\Testing\assertType;

class A {}
/**
 * @param A|string|int $x
 */
function bar($x): void {
    if ($x instanceof A || is_string($x)) {
        assertType('A|string', $x);
        $_ = 1;
    }
}

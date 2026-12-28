<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/or_mixed_instanceof_and_type_fn_three_way_narrows_to_union.phpt. See README.md.
//
// A 3-way-or-more `||` chain mixing instanceof and is_TYPE() disjuncts on
// the same variable (e.g. `$x instanceof A || is_string($x) || $x instanceof
// B`) narrows to the full union — the 2-way case already worked, but a
// nested `||` on the left-associative parse tree wasn't recursed into. A
// chain that mixes in a different variable still bails out (no narrowing, no
// crash).

namespace MirOrMixedInstanceofAndTypeFnThreeWayNarrowsToUnion;

use function PHPStan\Testing\assertType;

class A {}
class B {}

/**
 * @param A|B|string|int $x
 */
function threeWay($x): void {
    if ($x instanceof A || is_string($x) || $x instanceof B) {
        assertType('A|string|B', $x);
        $_ = 1;
    }
}

/**
 * @param A|B|string|int $x
 */
function threeWayReordered($x): void {
    if (is_string($x) || $x instanceof A || $x instanceof B) {
        assertType('string|A|B', $x);
        $_ = 1;
    }
}

/**
 * @param A|string|int $x
 * @param B|string|int $y
 */
function differentVariablesStillBail($x, $y): void {
    if ($x instanceof A || is_string($y) || $x instanceof B) {
        // mir: A|string|int. PHP does not enforce the `@param`, so `$x` can
        // still turn out to be a `B`.
        assertType('A|string|int|B', $x);
        $_ = 1;
    }
}

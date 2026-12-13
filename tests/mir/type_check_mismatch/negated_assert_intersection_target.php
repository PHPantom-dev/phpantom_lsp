<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/negated_assert_intersection_target.phpt. See README.md.
//
// `negate_assertion_type` had no arm for a `TIntersection` target — a
// `@psalm-assert !(A&B) $v` on a `(A&B)|C` value fell to the catch-all and
// left the type unchanged instead of excluding the intersection-satisfying
// atom and narrowing to `C`.

namespace MirNegatedAssertIntersectionTarget;

use function PHPStan\Testing\assertType;

interface A {}
interface B {}
class C {}

/**
 * @param mixed $v
 * @psalm-assert !(A&B) $v
 */
function assertNotBoth($v): void {}

/** @param (A&B)|C $v */
function test($v): void {
    assertNotBoth($v);
    assertType('C', $v);
    echo "ok";
}

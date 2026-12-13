<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/isset_or_rhs_narrowing_scoped_to_rhs_path.phpt. See README.md.
//
// `!isset($x) || $y instanceof Foo` is true via two disjoint paths: $x unset
// (says nothing about $y), or $x set AND $y instanceof Foo. Narrowing $y to
// Foo must not leak into the merged true-branch, since $y stays Foo|Bar on
// the "$x unset" path — narrowing it down to plain Foo there would mask a
// genuine error if the branch body went on to call a Bar-only method
// assuming $y could never be Bar.

namespace MirIssetOrRhsNarrowingScopedToRhsPath;

use function PHPStan\Testing\assertType;

final class Foo {}
final class Bar {}

/** @param Foo|Bar $y */
function test(?int $x, $y): void {
    if (!isset($x) || $y instanceof Foo) {
        assertType('Foo|Bar', $y);
        $_ = $y;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/instanceof_false_branch_excludes_closure.phpt. See README.md.
//
// The false branch of `$x instanceof Closure` must exclude a `Closure():
// R`-typed atom from the value's type, the same way a TNamedObject atom is
// already excluded — filter_out_instanceof_match had no TClosure arm, so the
// false branch (and its reuse by is_a()'s false branch / negated instanceof)
// silently kept the impossible Closure atom alive.

namespace MirInstanceofFalseBranchExcludesClosure;

use function PHPStan\Testing\assertType;
use Closure;

class Foo {}

/**
 * @param Foo|Closure(): Foo $x
 */
function falseBranchExcludesClosure(Foo|Closure $x): void {
    if ($x instanceof Closure) {
        return;
    }
    assertType('Foo', $x);
    $_ = 1;
}

/**
 * @param Foo|Closure(): Foo $x
 */
function negatedInstanceofExcludesClosure(Foo|Closure $x): void {
    if (!($x instanceof Closure)) {
        assertType('Foo', $x);
        $_ = 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/method_exists_false_branch_excludes_scalar.phpt. See README.md.
//
// method_exists()/property_exists() false branch also excludes non-object/
// non-string atoms — PHP throws TypeError for those regardless of which
// boolean the call returns, so reaching the false branch proves it too.

namespace MirMethodExistsFalseBranchExcludesScalar;

use function PHPStan\Testing\assertType;

class Foo { public function bar(): void {} }

/** @param int|Foo $x */
function test_method_exists_false_branch($x): void {
    if (!method_exists($x, 'bar')) {
        assertType('Foo', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `int|Foo`)
        $_ = $x;
    }
}

/** @param int|Foo $x */
function test_property_exists_false_branch($x): void {
    if (!property_exists($x, 'bar')) {
        assertType('Foo', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `int|Foo`)
        $_ = $x;
    }
}

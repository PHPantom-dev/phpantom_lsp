<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/override_native_return_narrower_than_parent_docblock.phpt. See README.md.
//
// A narrower native return type on an override is not replaced by the
// parent's docblock

namespace MirOverrideNativeReturnNarrowerThanParentDocblock;

use function PHPStan\Testing\assertType;

/** @template T */
abstract class Base {
    /** @return Base<T> */
    abstract public function self(): Base;
}

/**
 * @template T
 * @extends Base<T>
 */
final class Child extends Base {
    public function self(): Child { return $this; }
}

function sink(mixed $x): void {}

/** @param Child<int> $c */
function run(Child $c): void {
    $r = $c->self();
    assertType('Child', $r);
    sink($r);
}

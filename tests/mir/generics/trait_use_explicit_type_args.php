<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/trait_use_explicit_type_args.phpt. See README.md.
//
// `@use TraitName<T>` binds a used trait's own `@template` from an explicit
// type-argument list, instead of always falling back to `mixed`.

namespace MirTraitUseExplicitTypeArgs;

use function PHPStan\Testing\assertType;

/** @template T */
trait Container {
    /** @var T */
    protected $value;
    /** @return T */
    public function get() { return $this->value; }
}

/** @use Container<int> */
class IntBox {
    use Container;
}

/** @use Container<string> */
class StringBox {
    use Container;
}

function readsIntBox(IntBox $box): void {
    assertType('int', $box->get());
    $_ = 1;
}

function readsStringBox(StringBox $box): void {
    assertType('string', $box->get());
    $_ = 1;
}

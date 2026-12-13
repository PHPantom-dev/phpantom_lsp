<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/trait_property_var_docblock_refines_native_hint.phpt. See README.md.
//
// FN: a trait property's @var docblock was ignored entirely — only the
// native type hint was ever used, unlike the equivalent class property.

namespace MirTraitPropertyVarDocblockRefinesNativeHint;

use function PHPStan\Testing\assertType;

trait HasCount {
    /** @var int */
    public mixed $count;
}
class Foo {
    use HasCount;

    public function test(): void {
        $c = $this->count;
        assertType('int', $c); // SKIP A trait property's `@var` does not refine its native type (PHPantom gives `mixed`)
        echo '';
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/inherited_via_inheritdoc.phpt. See README.md.
//
// @psalm-self-out is inherited through @inheritDoc, the same way return
// type, params, and throws already are — an override that redeclares no
// docblock of its own still retypes the receiver.

namespace MirInheritedViaInheritdoc;

use function PHPStan\Testing\assertType;

class Base {
    /** @psalm-self-out Ready */
    public function touch(): void {}
}
class Ready extends Base {}

class Sub extends Base {
    /** @inheritDoc */
    public function touch(): void {}
}

$x = new Sub();
$x->touch();
assertType('Ready', $x); // SKIP A `@psalm-self-out` is not inherited through `@inheritDoc` (PHPantom gives `Sub`)
$_ = 1;

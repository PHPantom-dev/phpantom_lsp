<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/static_resolves_to_late_bound_class.phpt. See README.md.
//
// @psalm-self-out static resolves to the actual (late-bound) receiver class,
// not the class that declares the method.

namespace MirStaticResolvesToLateBoundClass;

use function PHPStan\Testing\assertType;

class Base {
    /** @psalm-self-out static */
    public function touch(): void {}
}
class Sub extends Base {}

$s = new Sub();
$s->touch();
assertType('Sub', $s);
$_ = 1;

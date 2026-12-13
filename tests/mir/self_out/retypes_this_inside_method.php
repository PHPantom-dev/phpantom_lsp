<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/retypes_this_inside_method.phpt. See README.md.
//
// @psalm-self-out also retypes `$this` when a method calls another self-out
// method on itself.

namespace MirRetypesThisInsideMethod;

use function PHPStan\Testing\assertType;

class MaybeString {
    /** @psalm-self-out ReadyString */
    public function withValue(string $v): void {}

    public function chain(): void {
        $this->withValue("x");
        assertType('ReadyString', $this);
        $_ = 1;
    }
}
class ReadyString extends MaybeString {}

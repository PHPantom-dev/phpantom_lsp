<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/basic_retype.phpt. See README.md.
//
// @psalm-self-out retypes the receiver variable to the declared type after
// the call returns.

namespace MirBasicRetype;

use function PHPStan\Testing\assertType;

class MaybeString {
    /** @psalm-self-out ReadyString */
    public function withValue(string $v): void {}
}
class ReadyString extends MaybeString {}

$m = new MaybeString();
$m->withValue("hi");
assertType('ReadyString', $m);
$_ = 1;

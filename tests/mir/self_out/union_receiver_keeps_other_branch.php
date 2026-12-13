<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/union_receiver_keeps_other_branch.phpt. See README.md.
//
// When only one branch of a union receiver declares @psalm-self-out, the
// other branch's type must survive in the retyped union — not get silently
// overwritten by whichever atomic happened to be resolved last.

namespace MirUnionReceiverKeepsOtherBranch;

use function PHPStan\Testing\assertType;

class A {
    /** @psalm-self-out AReady */
    public function touch(): void {}
}
class AReady extends A {}

class B {
    public function touch(): void {}
}

/** @param A|B $x */
function test($x): void {
    $x->touch();
    assertType('AReady|B', $x);
    $_ = 1;
}

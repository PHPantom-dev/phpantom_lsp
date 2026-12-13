<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/finally_sees_mid_try_exception_state.phpt. See README.md.
//
// Inside `finally`, a variable reassigned partway through the try body may
// hold any value it had after a statement of the try body

namespace MirFinallySeesMidTryExceptionState;

use function PHPStan\Testing\assertType;

class A {}
class B {}
function risky(): void {}
function f(): void {
    $x = null;
    try {
        $x = new A();
        risky();
        $x = new B();
    } finally {
        assertType('B|A', $x); // mir says `B|A|null`; `$x` is an `A` before anything that can throw.
        echo get_class($x);
    }
}

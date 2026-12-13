<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/is_callable_narrows_named_object_keeps_own_class.phpt. See README.md.
//
// Negative control for the L30 fix: a receiver already typed as a concrete
// class (not bare `object`) must keep its own class through `is_callable()`
// narrowing, not get widened to a generic callable — only a bare `object`
// lacks enough information to do better.

namespace MirIsCallableNarrowsNamedObjectKeepsOwnClass;

use function PHPStan\Testing\assertType;

class Handler {
    public function __invoke(): void {}
}

function test(Handler $h): void {
    if (is_callable($h)) {
        assertType('Handler', $h);
        $x = $h;
    }
}

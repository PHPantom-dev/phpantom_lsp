<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/switch_fallthrough_instanceof_narrows_to_union.phpt. See README.md.
//
// FP: a `switch(true)` case label with an empty body falls through into the
// next case's body — the shared body executes whenever EITHER label's
// condition matched, OR semantics, so $foo must narrow to A|B there, not
// just the last label's class (B). Each case started narrowing from a fresh
// branch of the pre-switch state, discarding the earlier fallen-through
// label's narrowing entirely.

namespace MirSwitchFallthroughInstanceofNarrowsToUnion;

use function PHPStan\Testing\assertType;

interface Foo {}
class A implements Foo {}
class B implements Foo {}

function bar(Foo $foo): void {
    switch (true) {
        case $foo instanceof A:
        case $foo instanceof B:
            assertType('A|B', $foo);
            $_ = 1;
            break;
    }
}

function bar_literal(int $x): void {
    switch ($x) {
        case 1:
        case 2:
            assertType('1|2', $x);
            $_ = 1;
            break;
    }
}

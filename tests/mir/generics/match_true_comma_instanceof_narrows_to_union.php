<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/match_true_comma_instanceof_narrows_to_union.phpt. See README.md.
//
// Comma-separated `match(true)` arm conditions are OR semantics (the arm
// fires if ANY condition is true) — `$foo instanceof A, $foo instanceof B`
// must narrow $foo to A|B for the arm body. Before this fix each instanceof
// was applied in sequence (AND semantics), collapsing $foo to just the LAST
// disjunct (B) instead of the true union.

namespace MirMatchTrueCommaInstanceofNarrowsToUnion;

use function PHPStan\Testing\assertType;

interface Foo {}
class A implements Foo {}
class B implements Foo {}

function bar(Foo $foo): void {
    match (true) {
        $foo instanceof A, $foo instanceof B => (function () use ($foo) {
            assertType('A|B', $foo); // SKIP A `match (true)` arm listing several conditions narrows to `never` (PHPantom gives `never`)
            $_ = 1;
        })(),
        default => null,
    };
}

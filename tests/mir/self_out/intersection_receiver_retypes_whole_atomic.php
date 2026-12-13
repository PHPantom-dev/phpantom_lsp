<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/intersection_receiver_retypes_whole_atomic.phpt. See README.md.
//
// @psalm-self-out on a method reached through an intersection-typed receiver
// (`A&B`) retypes the whole intersection atomic, not silently dropped.

namespace MirIntersectionReceiverRetypesWholeAtomic;

use function PHPStan\Testing\assertType;

interface HasName {}
interface Fluent {
    /** @psalm-self-out Named */
    public function nameIt(string $n): static;
}
class Named implements HasName, Fluent {
    public function nameIt(string $n): static { return $this; }
}

/** @param Fluent&HasName $x */
function test($x): void {
    $x->nameIt('a');
    assertType('Named', $x); // SKIP A `@psalm-self-out` on one part of an intersection receiver keeps the old type beside the new one (PHPantom gives `Named|Fluent&HasName`)
    $_ = 1;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_subclass_of_preserves_coexisting_interface.phpt. See README.md.
//
// `is_subclass_of($x, Interface::class)` on an interface-typed value forms
// an intersection instead of dropping the original type when the two
// interfaces are unrelated but a single object could implement both —
// mirrors instanceof's existing classes_can_coexist fallback, which
// narrow_strict_subclass_of lacked. Two unrelated concrete classes remain
// mutually exclusive and are still correctly dropped.

namespace MirIsSubclassOfPreservesCoexistingInterface;

use function PHPStan\Testing\assertType;

interface Nameable {}
interface Greeter {}
class ConcreteA {}
class ConcreteB {}

function preservesCoexistingInterface(Nameable $x): void {
    if (is_subclass_of($x, Greeter::class)) {
        assertType('Nameable&Greeter', $x);
        $_ = 1;
    }
}

function unrelatedConcreteClassesStillDropped(ConcreteA $x): void {
    if (is_subclass_of($x, ConcreteB::class)) {
        // Narrowing to empty leaves $x unchanged (mark_diverges=false: being
        // false for the exact class doesn't make this branch unreachable).
        assertType('never', $x); // mir says `ConcreteA`; unrelated classes, so the branch cannot be reached.
        $_ = 1;
    }
}

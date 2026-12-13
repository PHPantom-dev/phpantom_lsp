<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_bool_prop_narrows_receiver_non_null.phpt. See README.md.
//
// Loose `$obj->prop == true` / `true == $obj->prop` narrows the receiver
// non-null the same way the strict `===` sibling already does — `null ==
// true` is false, so a true match against the literal `true` also proves the
// receiver wasn't null. Without it, a nullable receiver's own nullability
// leaks back into the property's resolved type even after the property
// itself narrowed correctly.

namespace MirLooseBoolPropNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

class Box {
    public ?bool $flag = null;
}

function rightOperand(?Box $x): void {
    if ($x->flag == true) {
        assertType('true', $x->flag);
        $_ = 1;
    }
}

function leftOperand(?Box $x): void {
    if (true == $x->flag) {
        assertType('true', $x->flag);
        $_ = 1;
    }
}

function falseMatchDoesNotNarrowNonNull(?Box $x): void {
    if ($x->flag == false) {
        // `null == false` is true, so a false-literal match does NOT
        // prove the receiver non-null — flag's own type still admits null.
        assertType('false|null', $x->flag);
        $_ = 1;
    }
}

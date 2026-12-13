<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/prop_assignment_as_condition_narrows_receiver_non_null.phpt. See README.md.
//
// `if ($obj->prop = expr)` narrowed the property's truthy/falsy type but
// never narrowed the receiver non-null, even though reaching the assignment
// at all — regardless of which branch is taken — already proves it: PHP
// fatals assigning a property on a null receiver, unlike a plain read.

namespace MirPropAssignmentAsConditionNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var string */
    public $name;
}

function narrowsReceiverTrueBranch(?Holder $h): void {
    if ($h->name = computeName()) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function narrowsReceiverFalseBranch(?Holder $h): void {
    if ($h->name = computeName()) {
    } else {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function computeName(): string {
    return 'x';
}

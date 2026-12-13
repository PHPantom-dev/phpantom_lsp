<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_is_subclass_of_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `is_a($obj->prop, X::class)` / `is_subclass_of($obj->prop, X::class)` /
// `get_parent_class($obj->prop) === X::class` (which reuses the same
// is_subclass_of narrowing) all proved the property but never called
// narrow_receiver_non_null_on_prop_match, unlike the direct `$x instanceof
// Y` arm — $obj itself stayed nullable even though a true result is only
// possible when $obj->prop is a real (non-null) value, which requires $obj
// itself to be non-null.

namespace MirIsAIsSubclassOfPropNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

class Base {}
class Derived extends Base {}

final class Holder {
    /** @var Derived|null */
    public $child;
}

function isANarrowsReceiver(?Holder $h): void {
    if (is_a($h->child, Base::class)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function isSubclassOfNarrowsReceiver(?Holder $h): void {
    if (is_subclass_of($h->child, Base::class)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function getParentClassNarrowsReceiver(?Holder $h): void {
    if (get_parent_class($h->child) === Base::class) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function isSubclassOfFalseBranchDoesNotNarrowReceiver(?Holder $h): void {
    if (!is_subclass_of($h->child, Base::class)) {
        assertType('Holder|null', $h);
        $_ = 1;
    }
}

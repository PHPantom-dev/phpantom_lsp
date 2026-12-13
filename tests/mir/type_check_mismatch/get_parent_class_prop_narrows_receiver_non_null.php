<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_parent_class_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `get_parent_class($obj->prop) === 'X'` narrows the receiver non-null in
// BOTH branches — get_parent_class(null) throws a TypeError, so reaching
// either comparison result proves the receiver was non-null. The helper
// wrongly gated this on the comparison's own truth value instead of always
// applying it.

use function PHPStan\Testing\assertType;

class Base {}
class Foo extends Base {}
class Container {
    public ?Foo $child = null;
}

function trueBranchNarrowsReceiver(?Container $c): void {
    if (get_parent_class($c->child) === 'Base') {
        assertType('Container', $c); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Container`)
        $_ = 1;
    }
}

function falseBranchAlsoNarrowsReceiver(?Container $c): void {
    if (get_parent_class($c->child) !== 'Base') {
        assertType('Container', $c); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Container`)
        $_ = 1;
    }
}

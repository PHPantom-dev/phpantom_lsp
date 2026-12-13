<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_debug_type_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `get_debug_type($obj->prop) === Foo::class` (both operand orders) and `===
// 'Foo'` all proved the property non-`Foo`-or-not but never called
// narrow_receiver_non_null_on_prop_match, unlike the identical get_class()
// idiom right next to them in the dispatch — $obj itself stayed nullable.

use function PHPStan\Testing\assertType;

class Foo {}

final class Holder {
    /** @var Foo|null */
    public $obj;
}

function narrowsClassConst(?Holder $h): void {
    if (get_debug_type($h->obj) === Foo::class) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function narrowsClassConstSymmetric(?Holder $h): void {
    if (Foo::class === get_debug_type($h->obj)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function narrowsStringLiteral(?Holder $h): void {
    if (get_debug_type($h->obj) === 'Foo') {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

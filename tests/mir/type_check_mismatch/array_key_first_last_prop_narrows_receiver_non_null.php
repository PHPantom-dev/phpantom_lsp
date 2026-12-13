<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_first_last_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `array_key_first($obj->prop) op null`/`array_key_last(...)` narrows the
// receiver non-null in both branches — array_key_first(null)/
// array_key_last(null) throw a TypeError, so reaching either comparison
// result proves the receiver was non-null.
// narrow_prop_array_key_first_or_last_null never called
// narrow_receiver_non_null_on_prop_match at all.

namespace MirArrayKeyFirstLastPropNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

class Box {
    /** @var array */
    public $items = [];
}

function keyFirstNonNullNarrowsReceiver(?Box $b): void {
    if (array_key_first($b->items) !== null) {
        assertType('Box', $b); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function keyFirstNullAlsoNarrowsReceiver(?Box $b): void {
    if (array_key_first($b->items) === null) {
        assertType('Box', $b); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function keyLastNonNullNarrowsReceiver(?Box $b): void {
    if (array_key_last($b->items) !== null) {
        assertType('Box', $b); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

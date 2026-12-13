<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `array_key_exists('k', $h->data)` throws TypeError on a null 2nd arg, so
// reaching EITHER branch already proves $h->data (and thus $h) was non-null
// — but the prop arm never called narrow_receiver_non_null_on_prop_match
// like every sibling arm (class_exists, str_contains, in_array, ...) does.

namespace MirArrayKeyExistsPropNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var array */
    public $data = [];
}

function narrowsReceiverTrueBranch(?Holder $h): void {
    if (array_key_exists('id', $h->data)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function narrowsReceiverFalseBranch(?Holder $h): void {
    if (!array_key_exists('id', $h->data)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

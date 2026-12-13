<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `in_array($obj->prop, [...])` narrows the receiver non-null on a true
// match — a strict match can never match a null receiver's coerced-to-null
// property (the haystack never contains a literal null element), and a loose
// match only can when the haystack contains a falsy literal (0, "", "0"),
// which the fix excludes.

namespace MirInArrayPropNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

class Box {
    public $status;
}

function strictMatchNarrowsReceiver(?Box $b): void {
    if (in_array($b->status, ['a', 'b'], true)) {
        assertType('Box', $b); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function looseMatchAgainstNonFalsyLiteralsNarrowsReceiver(?Box $b): void {
    if (in_array($b->status, ['a', 'b'])) {
        assertType('Box', $b); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function looseMatchAgainstFalsyLiteralDoesNotNarrowReceiver(?Box $b): void {
    // haystack contains "" — null loosely equals "", so a true match here
    // doesn't rule out $b being null.
    if (in_array($b->status, ['', 'a'])) {
        assertType('?Box', $b);
        $_ = 1;
    }
}

function looseMatchAgainstZeroDoesNotNarrowReceiver(?Box $b): void {
    // haystack contains 0 — null loosely equals 0.
    if (in_array($b->status, [0, 5])) {
        assertType('?Box', $b);
        $_ = 1;
    }
}

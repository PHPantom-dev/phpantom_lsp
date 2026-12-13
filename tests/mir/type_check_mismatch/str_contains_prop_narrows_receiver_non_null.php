<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/str_contains_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `str_contains($obj->prop,
// 'x')`/`str_starts_with(...)`/`str_ends_with(...)` true (with a non-empty
// literal needle) narrows the receiver non-null — a null receiver reads the
// property as null, which coerces to "", and a non-empty needle can never be
// found in "".

namespace MirStrContainsPropNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

class Box {
    public string $name = '';
}

function containsNarrowsReceiver(?Box $x): void {
    if (str_contains($x->name, 'a')) {
        assertType('Box', $x); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function startsWithNarrowsReceiver(?Box $x): void {
    if (str_starts_with($x->name, 'a')) {
        assertType('Box', $x); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function endsWithNarrowsReceiver(?Box $x): void {
    if (str_ends_with($x->name, 'a')) {
        assertType('Box', $x); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function falseBranchDoesNotProveReceiverNonNull(?Box $x): void {
    if (!str_contains($x->name, 'a')) {
        // A null receiver also reads $x->name as "", which doesn't
        // contain 'a' either — the false branch doesn't distinguish
        // "receiver null" from "receiver non-null without a match".
        assertType('?Box', $x);
        $_ = 1;
    }
}

function emptyNeedleDoesNotProveReceiverNonNull(?Box $x): void {
    if (str_contains($x->name, '')) {
        // Every string (including "" from a null receiver) contains "".
        assertType('?Box', $x);
        $_ = 1;
    }
}

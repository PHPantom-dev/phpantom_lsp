<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/psalm_assert_if_true_narrows_prop_receiver_non_null.phpt. See README.md.
//
// `@psalm-assert-if-true`/`-if-false` used as an `if` condition on a
// property-access argument narrows the receiver non-null too, mirroring
// every other narrowing arm in this file — `apply_docblock_assertions` set
// the property's own refined type but never proved the receiver itself
// wasn't null.

namespace MirPsalmAssertIfTrueNarrowsPropReceiverNonNull;

use function PHPStan\Testing\assertType;

class Bar {}

final class Holder {
    /** @var Bar|null */
    public $child;
}

/** @psalm-assert-if-true Bar $x */
function isBar(mixed $x): bool {
    return $x instanceof Bar;
}

/** @psalm-assert-if-false Bar $x */
function isNotBar(mixed $x): bool {
    return !($x instanceof Bar);
}

function trueBranchNarrowsReceiver(?Holder $h): void {
    if (isBar($h->child)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function falseBranchNarrowsReceiver(?Holder $h): void {
    if (!isNotBar($h->child)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

function outsideBranchDoesNotNarrow(?Holder $h): void {
    if (isBar($h->child)) {
        $_ = 1;
    }
    assertType('Holder|null', $h);
    $_ = 1;
}

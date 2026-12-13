<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/plain_prop_loose_null_matches_nullsafe_receiver_ambiguity.phpt. See README.md.
//
// Loose counterpart of
// plain_prop_null_matches_nullsafe_receiver_ambiguity.phpt: `$obj->prop ==
// null` on a nullable receiver must not mark the branch unreachable either —
// `narrow_prop_loose_null` skipped the nullable-receiver gate that
// `narrow_prop_null` already had. Non-nullable receivers keep diverging on a
// genuine contradiction.

namespace MirPlainPropLooseNullMatchesNullsafeReceiverAmbiguity;

use function PHPStan\Testing\assertType;

class Bar {}
class Holder {
    public Bar $prop;
}

// Positive: reachable when $h is null, so $h->prop keeps its
// receiver-null-ambiguous `Bar|null` type rather than being wrongly emptied.
function looseNullOnNullableReceiverReachable(?Holder $h): void {
    if ($h->prop == null) {
        assertType('Bar|null', $h->prop); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `never`, as PHPStan does; reading a property of `null` gives `null`)
        $_ = 1;
    }
}

// Positive: proving `!= null` also proves the receiver itself is non-null.
function looseNotNullProvesReceiverNonNull(?Holder $h): void {
    if ($h->prop != null) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

// Negative: a non-nullable receiver keeps the old, sound behavior — an
// object property can never be loose-null-equal, so this stays a genuine
// contradiction.
function looseNullOnNonNullableReceiverDiverges(Holder $h): void {
    if ($h->prop == null) {
        echo "unreachable";
    }
}

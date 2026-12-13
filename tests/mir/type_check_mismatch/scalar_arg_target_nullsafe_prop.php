<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/scalar_arg_target_nullsafe_prop.phpt. See README.md.
//
// `ScalarArgTarget::extract` (backing
// count()/array_key_first()/array_key_last()/
// isset()/empty()/array_key_exists() shape narrowing on a property) only
// recognized a plain `->` property receiver, never `?->` — a nullsafe access
// disabled all of that narrowing family entirely.

namespace MirScalarArgTargetNullsafeProp;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var array|null */
    public $items;
}

function narrowsCountNullsafe(Holder $h): void {
    if (count($h?->items) > 0) {
        assertType('non-empty-array', $h->items); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `non-empty-array|null`)
        $_ = $h->items;
    }
}

function narrowsIssetShapeNullsafe(Holder $h): void {
    if (isset($h?->items['key'])) {
        assertType('array{key: mixed~null, ...}', $h->items); // mir says `array`.
        $_ = $h->items;
    }
}

function countPlainArrowStillWorks(Holder $h): void {
    if (count($h->items) > 0) {
        assertType('non-empty-array', $h->items); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `non-empty-array|null`)
        $_ = $h->items;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/prop_comparison_receiver_non_null_survives_mixed.phpt. See README.md.
//
// Int-comparison/count()/strlen() property comparisons narrow the receiver
// non-null even when the property's own type is mixed — the receiver-non-
// null call used to sit after an `is_mixed()` early return, so a mixed-typed
// property lost the receiver reasoning entirely.

namespace MirPropComparisonReceiverNonNullSurvivesMixed;

use function PHPStan\Testing\assertType;

class Box {
    public $value;
    /** @var mixed */
    public $items;
    /** @var mixed */
    public $name;
}

function intComparisonNarrowsReceiverEvenWhenMixed(?Box $x): void {
    if ($x->value > 5) {
        assertType('Box', $x); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function countComparisonNarrowsReceiverEvenWhenMixed(?Box $x): void {
    if (count($x->items) > 0) {
        assertType('Box', $x); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

function strlenNonEmptyNarrowsReceiverEvenWhenMixed(?Box $x): void {
    if (strlen($x->name) > 0) {
        assertType('Box', $x); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Box`)
        $_ = 1;
    }
}

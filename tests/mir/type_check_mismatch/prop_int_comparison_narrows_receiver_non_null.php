<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/prop_int_comparison_narrows_receiver_non_null.phpt. See README.md.
//
// `$obj->prop > N` / `>= N` / `< N` / `<= N` proved the property's own
// narrowed range but never called narrow_receiver_non_null_on_prop_match
// even when int_comparison_excludes_null proves the comparison couldn't have
// been satisfied by a null receiver — $obj itself stayed nullable.

namespace MirPropIntComparisonNarrowsReceiverNonNull;

use function PHPStan\Testing\assertType;

final class Node {
    /** @var int|null */
    public $value;
}

function greaterThanNonzeroNarrowsReceiver(?Node $n): void {
    if ($n->value > 5) {
        assertType('Node', $n); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Node`)
        $_ = 1;
    }
}

function greaterOrEqualNonzeroNarrowsReceiver(?Node $n): void {
    if ($n->value >= 5) {
        assertType('Node', $n); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Node`)
        $_ = 1;
    }
}

function greaterOrEqualZeroDoesNotNarrowReceiver(?Node $n): void {
    if ($n->value >= 0) {
        assertType('Node|null', $n);
        $_ = 1;
    }
}

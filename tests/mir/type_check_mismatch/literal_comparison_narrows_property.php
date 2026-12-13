<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/literal_comparison_narrows_property.phpt. See README.md.
//
// Literal bool/int/string `===` comparisons narrow property receivers, same
// as they already do for plain variables — extract_prop_access was missing
// from these three arms even though the null/enum-case arms already support
// it.

namespace MirLiteralComparisonNarrowsProperty;

use function PHPStan\Testing\assertType;

class Holder {
    public bool|string $flag = true;
    /** @var 1|2|3 */
    public $count = 1;
    /** @var 'active'|'inactive'|'pending' */
    public $status = 'active';
}

function narrowsBoolTrue(Holder $h): void {
    if ($h->flag === true) {
        $x = $h->flag;
        assertType('true', $x);
        $_ = $x;
    }
}

function narrowsBoolFalseSymmetric(Holder $h): void {
    if (false === $h->flag) {
        $x = $h->flag;
        assertType('false', $x);
        $_ = $x;
    }
}

function narrowsIntLiteral(Holder $h): void {
    if ($h->count === 2) {
        $x = $h->count;
        assertType('2', $x);
        $_ = $x;
    }
}

function narrowsIntLiteralSymmetric(Holder $h): void {
    if (2 === $h->count) {
        $x = $h->count;
        assertType('2', $x);
        $_ = $x;
    }
}

function narrowsStringLiteral(Holder $h): void {
    if ($h->status === 'active') {
        $x = $h->status;
        assertType("'active'", $x);
        $_ = $x;
    }
}

function narrowsStringLiteralSymmetric(Holder $h): void {
    if ('active' === $h->status) {
        $x = $h->status;
        assertType("'active'", $x);
        $_ = $x;
    }
}

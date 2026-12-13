<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_nullsafe_prop_haystack.phpt. See README.md.
//
// `extract_haystack_type`'s match arm explicitly listed
// `NullsafePropertyAccess` but called `extract_prop_access` (plain `->`
// only), which never matches it — the arm was dead code, so `in_array($x,
// $h?->tags, true)` never narrowed the needle.

namespace MirInArrayNullsafePropHaystack;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var array{0: 'a', 1: 'b', 2: 'c'} */
    public $tags = ['a', 'b', 'c'];
}

function narrowsNeedleViaNullsafeHaystack(Holder $h, string $x): void {
    if (in_array($x, $h?->tags, true)) {
        assertType("'a'|'b'|'c'", $x);
        $_ = $x;
    }
}

function narrowsNeedleViaPlainArrowStillWorks(Holder $h, string $x): void {
    if (in_array($x, $h->tags, true)) {
        assertType("'a'|'b'|'c'", $x);
        $_ = $x;
    }
}

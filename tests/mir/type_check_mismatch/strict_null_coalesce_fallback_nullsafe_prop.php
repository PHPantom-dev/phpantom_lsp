<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/strict_null_coalesce_fallback_nullsafe_prop.phpt. See README.md.
//
// `($obj->prop ?? FALLBACK) !== FALLBACK` (and its `?->` variant) narrows
// the receiver itself to non-null, not just the property — a nullable
// receiver's `->`/`?->` access coalesces straight to FALLBACK, so a non-
// FALLBACK result also proves the receiver wasn't null. Without this, a
// later plain read of the same property re-admits null via the receiver's
// own nullability. Also covers the `?->` extractor gap: the strict arm only
// matched plain `->`.

namespace MirStrictNullCoalesceFallbackNullsafeProp;

use function PHPStan\Testing\assertType;

final class Box {
    public ?string $value = null;
}

function narrowsOnFalseBranchNullsafe(?Box $box): void {
    if (($box?->value ?? 'default') !== 'default') {
        assertType('string', $box->value);
        $_ = 1;
    }
}

function reversedOperandsNullsafe(?Box $box): void {
    if ('default' !== ($box?->value ?? 'default')) {
        assertType('string', $box->value);
        $_ = 1;
    }
}

function trueBranchLeavesNullableNullsafe(?Box $box): void {
    if (($box?->value ?? 'default') === 'default') {
        assertType('?string', $box->value);
        $_ = 1;
    }
}

function narrowsReceiverOnPlainArrow(?Box $box): void {
    if (($box->value ?? 'default') !== 'default') {
        assertType('string', $box->value);
        $_ = 1;
    }
}

function narrowsReceiverOnLooseComparison(?Box $box): void {
    if (($box->value ?? 'default') != 'default') {
        assertType('string', $box->value);
        $_ = 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/isset_empty_truthy_nullsafe_prop.phpt. See README.md.
//
// `isset($obj?->prop)`, `!empty($obj?->prop)`, and bare `if ($obj?->prop)`
// must narrow the receiver itself to non-null (not just the property) — a
// null receiver's `->`/`?->` access is itself unset/falsy, so proving the
// condition true also proves the receiver wasn't null. Also fixes the
// extractor gap: all three arms only matched plain `->`, missing `?->`.

namespace MirIssetEmptyTruthyNullsafeProp;

use function PHPStan\Testing\assertType;

final class Box {
    public ?string $value = null;
}

function issetNullsafe(?Box $box): void {
    if (isset($box?->value)) {
        assertType('string', $box->value);
        $_ = 1;
    }
}

function bareTruthyNullsafe(?Box $box): void {
    if ($box?->value) {
        assertType('non-falsy-string', $box->value);
        $_ = 1;
    }
}

function emptyNullsafe(?Box $box): void {
    if (!empty($box?->value)) {
        assertType('non-falsy-string', $box->value);
        $_ = 1;
    }
}

function bareFalsyLeavesNullable(?Box $box): void {
    if (!$box?->value) {
        assertType("''|'0'|null", $box->value); // mir says `?string`.
        $_ = 1;
    }
}

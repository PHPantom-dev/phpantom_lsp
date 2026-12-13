<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/psalm_assert_if_true_narrows_nullsafe_prop_arg.phpt. See README.md.
//
// `@psalm-assert-if-true`/`-if-false` used as an `if` condition on a
// NULLSAFE property-access argument (`$h?->child`) never narrowed at all --
// apply_docblock_assertions used extract_prop_access (plain `->` only), not
// extract_any_prop_access, unlike every other narrowing arm in this file
// that already accepts both operator forms.

namespace MirPsalmAssertIfTrueNarrowsNullsafePropArg;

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

function trueBranchNarrowsReceiver(?Holder $h): void {
    if (isBar($h?->child)) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `Holder|null`)
        $_ = 1;
    }
}

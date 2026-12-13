<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/assert_if_true_method_call_through_nullsafe_property_receiver.phpt. See README.md.
//
// `@psalm-assert-if-true int $p` on a method reached through a NULLSAFE
// PROPERTY receiver (`$w?->inner->isInt($p)`) never narrowed — this is a
// different shape from an already-fixed sibling gap (the whole method CALL
// itself being nullsafe, `$v?->isPositive($x)`): here the call is a plain
// `MethodCall`, but `method_call_receiver_fqcn`'s object-resolution only
// tried `extract_prop_access` (plain `->` only), missing the nullsafe
// receiver chain `extract_any_prop_access` already handles elsewhere.

namespace MirAssertIfTrueMethodCallThroughNullsafePropertyReceiver;

use function PHPStan\Testing\assertType;

class Foo {
    /** @psalm-assert-if-true int $p */
    public function isInt($p): bool {
        return is_int($p);
    }
}

class Wrapper {
    public ?Foo $inner = null;
}

function check(?Wrapper $w, $p): void {
    if ($w?->inner->isInt($p)) {
        assertType('int', $p);
        $_ = 1;
    }
}

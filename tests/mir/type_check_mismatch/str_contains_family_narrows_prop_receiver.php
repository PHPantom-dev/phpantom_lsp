<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/str_contains_family_narrows_prop_receiver.phpt. See README.md.
//
// str_contains/str_starts_with/str_ends_with with a non-empty literal needle
// narrow a property-access haystack to non-empty-string too, not just a
// plain variable.

namespace MirStrContainsFamilyNarrowsPropReceiver;

use function PHPStan\Testing\assertType;

class Holder {
    public string $text = '';
}

function test_str_contains_prop(Holder $h): void {
    if (str_contains($h->text, 'x')) {
        assertType('non-falsy-string', $h->text); // mir says `non-empty-string`.
        $_ = $h->text;
    }
}

function test_str_starts_with_prop(Holder $h): void {
    if (str_starts_with($h->text, 'prefix')) {
        assertType('non-falsy-string', $h->text); // mir says `non-empty-string`.
        $_ = $h->text;
    }
}

function test_str_ends_with_prop(Holder $h): void {
    if (str_ends_with($h->text, 'suffix')) {
        assertType('non-falsy-string', $h->text); // mir says `non-empty-string`.
        $_ = $h->text;
    }
}

function test_empty_needle_prop_not_narrowed(Holder $h): void {
    if (str_contains($h->text, '')) {
        assertType('string', $h->text);
        $_ = $h->text;
    }
}

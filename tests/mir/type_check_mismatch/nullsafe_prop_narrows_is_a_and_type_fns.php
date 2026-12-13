<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/nullsafe_prop_narrows_is_a_and_type_fns.phpt. See README.md.
//
// is_a()/is_string()/in_array()'s property-argument extraction now
// recognizes a nullsafe (?->) property access the same as a plain (->) one,
// matching every other comparison-narrowing arm in the file.

namespace MirNullsafePropNarrowsIsAAndTypeFns;

use function PHPStan\Testing\assertType;

class Item {}
class SpecialItem extends Item {}

class Box {
    public ?Item $item = null;
    public string|int|null $scalar = null;
}

function narrowsIsA(Box $b): void {
    if (is_a($b?->item, SpecialItem::class)) {
        assertType('SpecialItem', $b->item);
        $_ = 1;
    }
}

function narrowsIsString(Box $b): void {
    if (is_string($b?->scalar)) {
        assertType('string', $b->scalar);
        $_ = 1;
    }
}

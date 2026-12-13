<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/strpos_array_search_narrow_property_receiver.phpt. See README.md.
//
// strpos()'s haystack and array_search()'s needle narrowing (the property
// counterparts of strpos_family_not_false_narrows_haystack.phpt and
// array_search_not_false_narrows_needle.phpt) — both extractors only ever
// recognized a plain-variable argument, not a property receiver.

namespace MirStrposArraySearchNarrowPropertyReceiver;

use function PHPStan\Testing\assertType;

final class Holder {
    public string $s = '';
    public string $mode = '';

    public function strposNarrowsHaystack(): void {
        if (strpos($this->s, 'x') !== false) {
            $_ = 1;
        }
    }

    public function arraySearchNarrowsNeedle(): void {
        if (array_search($this->mode, ['read', 'write', 'append']) !== false) {
            assertType('string', $this->mode); // mir says `"read"|"write"|"append"`.
            $_ = 1;
        }
    }
}

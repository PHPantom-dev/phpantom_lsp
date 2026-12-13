<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/isset_prop_array_access_strips_container_null_false.phpt. See README.md.
//
// `isset($this->prop['key'])` / `!empty($this->prop['key'])` strip
// null/false from the property container itself, the property-receiver
// counterpart of the existing plain-variable `isset($base['key'])` handling
// — `array_access_base_var` only ever recognized a plain variable base.

namespace MirIssetPropArrayAccessStripsContainerNullFalse;

use function PHPStan\Testing\assertType;

class Box {
    /** @var array<string, int>|false|null */
    public $data = null;
}

function issetNarrowsContainer(Box $x): void {
    if (isset($x->data['key'])) {
        assertType('array{key: int, ...<string, int>}', $x->data); // mir says `array<string, int>`.
        $_ = 1;
    }
}

function notEmptyNarrowsContainer(Box $x): void {
    if (!empty($x->data['key'])) {
        assertType('array<string, int>', $x->data); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array<string, int>|false|null`)
        $_ = 1;
    }
}

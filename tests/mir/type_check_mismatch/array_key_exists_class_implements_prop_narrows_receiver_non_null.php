<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_class_implements_prop_narrows_receiver_non_null.phpt. See README.md.
//
// `array_key_exists('Iface', class_implements($this->service))` true branch
// narrows the property via the same relationship a direct `$this->service
// instanceof Iface` proves, but never called
// narrow_receiver_non_null_on_prop_match like the direct instanceof arm does
// — the receiver itself stayed nullable.

use function PHPStan\Testing\assertType;

interface Loggable {}
class Service implements Loggable {}

final class Holder {
    /** @var Service|null */
    public $service;
}

function narrowsReceiver(?Holder $h): void {
    if (array_key_exists('Loggable', class_implements($h->service))) {
        assertType('Holder', $h); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `?Holder`)
        $_ = 1;
    }
}

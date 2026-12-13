<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/nullsafe_property_receiver_retypes_property.phpt. See README.md.
//
// @psalm-self-out through a NULLSAFE property-access receiver
// ($h?->factory?->prepare()) still silently no-oped after
// property_receiver_retypes_property.phpt's fix -- that fix only matched
// extract_prop_access (plain `->`), not extract_any_prop_access, so the
// nullsafe receiver form fell through unretyped.

namespace MirNullsafePropertyReceiverRetypesProperty;

use function PHPStan\Testing\assertType;

class Factory {}
class ReadyFactory extends Factory {
    public function build(): string {
        return "built";
    }
}

class Container {
    /** @psalm-self-out ReadyFactory */
    public function prepare(): void {}
}

class Holder {
    public ?Container $factory = null;
}

function test(?Holder $h): void {
    $h?->factory?->prepare();
    // Nullsafe short-circuit means the retyped result still carries |null
    // (matching the existing bare-variable-receiver nullsafe behavior) --
    // the bug this fixture targets is whether the retype to ReadyFactory
    // happens AT ALL for a nullsafe property-access receiver, not the null.
    assertType('ReadyFactory|null', $h->factory); // SKIP `@psalm-self-out` does not retype a property receiver (PHPantom gives `?Container`)
    $_ = 1;
}

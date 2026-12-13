<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/static_property_receiver_retypes_property.phpt. See README.md.
//
// @psalm-self-out through a STATIC-property-access receiver
// (Holder::$factory->prepare()) silently no-oped -- the write-back only
// matched a bare variable or an (any-form) instance-property receiver, never
// extract_static_prop_access.

namespace MirStaticPropertyReceiverRetypesProperty;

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
    public static Container $factory;
}

function test(): void {
    Holder::$factory->prepare();
    assertType('ReadyFactory', Holder::$factory); // SKIP `@psalm-self-out` does not retype a property receiver (PHPantom gives `Container`)
    $_ = 1;
    Holder::$factory->build();
}

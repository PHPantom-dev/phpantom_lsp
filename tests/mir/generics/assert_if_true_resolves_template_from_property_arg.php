<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/assert_if_true_resolves_template_from_property_arg.phpt. See README.md.
//
// Template-binding inference for an assert-if-true call resolves a template
// from a property-access argument, not just a bare variable — the template
// here (`T` from `$this->seedProp`) is decoupled from the narrowed target
// (`$target`, a plain variable) so only assertion_arg_type's own property-
// access gap is under test.

namespace MirAssertIfTrueResolvesTemplateFromPropertyArg;

use function PHPStan\Testing\assertType;

/**
 * @template T of object
 * @param T $seed
 * @psalm-assert-if-true T $target
 */
function matchesSeed($seed, mixed $target): bool {
    return $seed == $target;
}

class Animal {}
class Dog extends Animal {}

final class Holder {
    public Dog $seedProp;

    public function test(mixed $target): void {
        if (matchesSeed($this->seedProp, $target)) {
            assertType('Dog', $target);
            echo "ok";
        }
    }
}

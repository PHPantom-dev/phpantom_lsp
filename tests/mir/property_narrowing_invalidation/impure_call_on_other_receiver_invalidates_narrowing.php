<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/impure_call_on_other_receiver_invalidates_narrowing.phpt. See README.md.
//
// The receiver-scoped invalidation isn't special-cased to `$this` — calling
// an unproven method on ANY narrowed object variable must drop that object's
// own narrowing, since the callee's `$this` is that object.

namespace MirImpureCallOnOtherReceiverInvalidatesNarrowing;

use function PHPStan\Testing\assertType;

class Box {
    public ?string $value = null;

    public function reset(): void {
        if (rand(0, 1) === 1) {
            $this->value = null;
        }
    }
}

function test(Box $other): void {
    $other->value = 'set';
    assertType("'set'", $other->value); // mir says `string`.
    $_ = 1;
    $other->reset();
    assertType('string|null', $other->value);
    $_ = 1;
}

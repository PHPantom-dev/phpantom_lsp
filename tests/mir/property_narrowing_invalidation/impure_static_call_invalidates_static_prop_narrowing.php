<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/impure_static_call_invalidates_static_prop_narrowing.phpt. See README.md.
//
// A narrowed static property must not survive a call to an unproven static
// method of the same class (`Box::reset()`), and a `self::`/`static::`
// forwarding call to a non-static, unproven instance method must invalidate
// `$this`'s own narrowing the same way an explicit `$this->reset()` would. A
// `@pure` static call must not invalidate anything.

namespace MirImpureStaticCallInvalidatesStaticPropNarrowing;

use function PHPStan\Testing\assertType;

class Box {
    public static ?string $value = null;
    private ?string $user = null;

    public static function reset(): void {
        if (rand(0, 1) === 1) {
            self::$value = null;
        }
    }

    /** @pure */
    public static function label(): string {
        return 'box';
    }

    public function forward(): void {
        $this->user = 'set';
        assertType("'set'", $this->user); // mir says `string`.
        $_ = 1;
        self::forwardReset();
        assertType('string|null', $this->user);
        $_ = 1;
    }

    private function forwardReset(): void {
        if (rand(0, 1) === 1) {
            $this->user = null;
        }
    }
}

function staticCallInvalidates(): void {
    Box::$value = 'set';
    assertType("'set'", Box::$value); // mir says `string`.
    $_ = 1;
    Box::reset();
    assertType("'set'|null", Box::$value); // SKIP A call through a closure, a dynamic name or a static method keeps property narrowing it could change (PHPantom gives `'set'`; mir says `string|null`)
    $_ = 1;
}

function pureStaticCallPreserves(): void {
    Box::$value = 'set';
    Box::label();
    assertType("'set'", Box::$value); // mir says `string`.
    $_ = 1;
}

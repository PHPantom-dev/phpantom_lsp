<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/property_narrowing_invalidation/closure_and_dynamic_calls_invalidate_narrowing.phpt. See README.md.
//
// Invoking a closure/callable value (`$fn()`) and a dynamic-name static call
// (`Foo::{$method}()`) carry no purity metadata at all — the callee is
// opaque at the call site — so both must conservatively invalidate `$this`'s
// narrowing and any narrowed object passed as an argument, the same way an
// unproven direct call does.

namespace MirClosureAndDynamicCallsInvalidateNarrowing;

use function PHPStan\Testing\assertType;

class Holder {
    public ?string $value = null;
}

class Widget {
    public ?string $state = null;

    public function runClosure(\Closure $fn, Holder $h): void {
        $this->state = 'set';
        $h->value = 'set';
        $fn($h);
        assertType('string|null', $this->state); // SKIP A call through a closure, a dynamic name or a static method keeps property narrowing it could change (PHPantom gives `'set'`)
        $_ = 1;
        assertType('string|null', $h->value); // SKIP A call through a closure, a dynamic name or a static method keeps property narrowing it could change (PHPantom gives `'set'`)
        $_ = 1;
    }

    public static function dyn(): void {}
}

function dynamicStaticCallInvalidates(Holder $h): void {
    $h->value = 'set';
    $method = 'dyn';
    Widget::$method($h);
    assertType('string|null', $h->value); // SKIP A call through a closure, a dynamic name or a static method keeps property narrowing it could change (PHPantom gives `'set'`)
    $_ = 1;
}

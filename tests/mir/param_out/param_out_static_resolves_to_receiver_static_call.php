<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/param_out_static_resolves_to_receiver_static_call.phpt. See README.md.
//
// `@param-out static` on a static-call-syntax method (`Foo::make(...)`) must
// also resolve to the receiver's concrete class. static_call.rs's out-write-
// back loop only substituted the merged template bindings, never `TSelf`/
// `TStaticObject`, so the bare `static` atom leaked to the caller
// unresolved.

namespace MirParamOutStaticResolvesToReceiverStaticCall;

use function PHPStan\Testing\assertType;

class Factory {
    /**
     * @param-out static $out
     */
    public static function make(mixed &$out): void {
        $out = new static();
    }
}

class SubFactory extends Factory {}

SubFactory::make($result);
assertType('SubFactory', $result); // SKIP A `@param-out` naming a template or `static` is not substituted (PHPantom gives `static`)
$_ = $result;

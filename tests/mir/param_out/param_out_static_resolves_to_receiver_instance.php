<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/param_out_static_resolves_to_receiver_instance.phpt. See README.md.
//
// `@param-out static` on an instance method must resolve to the receiver's
// concrete class, the same way `@return static` already does. The out-write-
// back loop only substituted templates, never `TSelf`/`TStaticObject`, so
// the bare `static` atom leaked to the caller unresolved.

namespace MirParamOutStaticResolvesToReceiverInstance;

use function PHPStan\Testing\assertType;

class NodeA {
    /**
     * @param-out static $out
     */
    public function cloneInto(mixed &$out): void {
        $out = clone $this;
    }
}

class NodeB extends NodeA {}

$n = new NodeB();
$n->cloneInto($result);
assertType('NodeB', $result); // SKIP A `@param-out` naming a template or `static` is not substituted (PHPantom gives `static`)
$_ = $result;

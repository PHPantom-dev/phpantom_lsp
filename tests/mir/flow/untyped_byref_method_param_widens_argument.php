<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/untyped_byref_method_param_widens_argument.phpt. See README.md.
//
// An untyped by-ref param of a method, static method or constructor may
// write anything, so the argument becomes mixed.

namespace MirUntypedByrefMethodParamWidensArgument;

use function PHPStan\Testing\assertType;

final class K {
    public function __construct(&$c) { $c = 1; }
    public function m(&$c): void { $c = 1; }
    public static function s(&$c): void { $c = 1; }
}
function f(K $k): void {
    $a = [];
    $k->m($a);
    assertType('1', $a); // mir says `mixed`; read from the callee's body.
    echo 1;
    $b = [];
    K::s($b);
    assertType('1', $b); // mir says `mixed`; read from the callee's body.
    echo 1;
    $c = [];
    new K($c);
    assertType('1', $c); // mir says `mixed`; read from the callee's body.
    echo 1;
}

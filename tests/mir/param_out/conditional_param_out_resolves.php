<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/conditional_param_out_resolves.phpt. See README.md.
//
// A conditional `@param-out` resolves against the argument for functions,
// methods and static methods

namespace MirConditionalParamOutResolves;

use function PHPStan\Testing\assertType;
use stdClass;

/** @param-out ($o is object ? int : string) $o */
function setF(object|array &$o): void { $o = 1; }

final class Acc {
    /** @param-out ($o is object ? int : string) $o */
    public function set(object|array &$o): void { $o = 1; }

    /** @param-out ($o is object ? int : string) $o */
    public static function setS(object|array &$o): void { $o = 1; }
}

function f(Acc $acc, stdClass $a, stdClass $b, stdClass $c): void {
    setF($a);
    assertType('int', $a);
    echo $a;
    $acc->set($b);
    assertType('int', $b);
    echo $b;
    Acc::setS($c);
    assertType('int', $c);
    echo $c;
}

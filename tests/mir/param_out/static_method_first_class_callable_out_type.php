<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/static_method_first_class_callable_out_type.phpt. See README.md.
//
// @param-out type is preserved when a static method is captured as a first-
// class callable. $out should be int (from @param-out int), not mixed.

namespace MirStaticMethodFirstClassCallableOutType;

use function PHPStan\Testing\assertType;

class Counter {
    /**
     * @param-out int $n
     */
    public static function next(mixed &$n): void {
        static $i = 0;
        $n = ++$i;
    }
}

$fn = Counter::next(...);
$fn($out);
assertType('int', $out); // SKIP A by-reference argument through a first-class callable or an invokable object is not written back (PHPantom gives nothing)
echo $out;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/method_first_class_callable_out_type.phpt. See README.md.
//
// @param-out type is preserved when an instance method is captured as a
// first-class callable. $result should be string (from @param-out string),
// not mixed.

namespace MirMethodFirstClassCallableOutType;

use function PHPStan\Testing\assertType;

class Formatter {
    /**
     * @param-out string $out
     */
    public function format(mixed &$out, string $prefix): void {
        $out = $prefix . '!';
    }
}

$f = new Formatter();
$fn = $f->format(...);
$fn($result, 'hello');
assertType('string', $result); // SKIP A by-reference argument through a first-class callable or an invokable object is not written back (PHPantom gives nothing)
echo $result;

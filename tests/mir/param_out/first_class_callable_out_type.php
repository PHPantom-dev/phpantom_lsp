<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/first_class_callable_out_type.phpt. See README.md.
//
// @param-out type is preserved when a function is captured as a first-class
// callable. $id should be int (from @param-out int), not mixed.

namespace MirFirstClassCallableOutType;

use function PHPStan\Testing\assertType;

/**
 * @param-out int $n
 */
function nextId(mixed &$n): void {
    static $counter = 0;
    $n = ++$counter;
}

$gen = nextId(...);
$gen($id);
assertType('int', $id); // SKIP A by-reference argument through a first-class callable or an invokable object is not written back (PHPantom gives nothing)
echo $id;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_closure_inferred_return.phpt. See README.md.
//
// array_map infers the result element type from a closure with no explicit
// return type

namespace MirArrayMapClosureInferredReturn;

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}
/** @param list<Foo> $items */
function test(array $items): void {
    $r = array_map(function (Foo $f) {
        return new Bar();
    }, $items);
    assertType('list<Bar>', $r);
    $_ = $r;
}

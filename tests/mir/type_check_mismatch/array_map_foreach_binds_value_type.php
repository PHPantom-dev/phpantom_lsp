<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_map_foreach_binds_value_type.phpt. See README.md.
//
// foreach over an array_map result binds the loop variable to the callback
// return type

namespace MirArrayMapForeachBindsValueType;

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}
/** @param list<Foo> $items */
function test(array $items): void {
    $mapped = array_map(fn(Foo $f): Bar => new Bar(), $items);
    foreach ($mapped as $m) {
        assertType('Bar', $m);
        $_ = $m;
    }
}

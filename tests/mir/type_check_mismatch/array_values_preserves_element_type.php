<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_values_preserves_element_type.phpt. See README.md.
//
// array_values returns a list preserving the source value type

namespace MirArrayValuesPreservesElementType;

use function PHPStan\Testing\assertType;

class Foo {}
/** @param array<string, Foo> $arr */
function test(array $arr): void {
    $vals = array_values($arr);
    assertType('list<Foo>', $vals);
    $_ = $vals;
}

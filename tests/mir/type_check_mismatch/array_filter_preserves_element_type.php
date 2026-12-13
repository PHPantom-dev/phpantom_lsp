<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_filter_preserves_element_type.phpt. See README.md.
//
// array_filter preserves the source array key and value types

namespace MirArrayFilterPreservesElementType;

use function PHPStan\Testing\assertType;

class Foo {}
/** @param array<string, Foo> $arr */
function test(array $arr): void {
    $r = array_filter($arr, fn(Foo $f): bool => true);
    assertType('array<string, Foo>', $r);
    $_ = $r;
}

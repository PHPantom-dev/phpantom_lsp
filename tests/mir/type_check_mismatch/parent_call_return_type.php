<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/parent_call_return_type.phpt. See README.md.
//
// Return type of parent:: call is correctly inferred

namespace MirParentCallReturnType;

use function PHPStan\Testing\assertType;

class Base {
    public function getFoo(): string { return "x"; }
}
class Child extends Base {
    public function test(): void {
        $result = parent::getFoo();
        assertType('string', $result);
        $_ = $result;
    }
}

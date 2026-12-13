<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/parent_typed_param_method_call.phpt. See README.md.
//
// Method call on a parent-typed parameter resolves via parent class

namespace MirParentTypedParamMethodCall;

use function PHPStan\Testing\assertType;

class Base {
    public function getFoo(): string { return "x"; }
}
class Child extends Base {
    public function test(parent $x): void {
        $result = $x->getFoo();
        assertType('string', $result);
        $_ = $result;
    }
}

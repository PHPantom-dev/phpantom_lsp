<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/parent_const_infers_literal_type.phpt. See README.md.
//
// parent::CONST resolves to the parent class constant's literal type.

namespace MirParentConstInfersLiteralType;

use function PHPStan\Testing\assertType;

class Base {
    const MAX = 100;
    const PREFIX = 'app_';
}
class Child extends Base {
    public function check(): void {
        $m = parent::MAX;
        assertType('100', $m);
        $_ = $m;

        $p = parent::PREFIX;
        assertType("'app_'", $p);
        $_ = $p;
    }
}

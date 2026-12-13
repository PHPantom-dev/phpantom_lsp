<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/compound_concat_assign_to_property_updates_tracked_type.phpt. See README.md.
//
// $this->prop .= 'x' updates the property's flow-tracked type instead of
// leaving it stale.

namespace MirCompoundConcatAssignToPropertyUpdatesTrackedType;

use function PHPStan\Testing\assertType;

class Foo {
    public string $log = '';

    public function run(): void {
        $this->log = 'a';
        $this->log .= 'b';
        $x = $this->log;
        assertType("'ab'", $x);
        $_ = $x;
    }
}

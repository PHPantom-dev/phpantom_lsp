<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/object_variable_const_infers_literal_type.phpt. See README.md.
//
// $obj::CONST (constant access through an object-instance variable) resolves
// to the constant's literal type instead of falling back to mixed.

namespace MirObjectVariableConstInfersLiteralType;

use function PHPStan\Testing\assertType;

class Suit {
    const HEARTS = 'H';
    const MAX = 100;
}

function check(Suit $s): void {
    $h = $s::HEARTS;
    assertType("'H'", $h);
    $_ = $h;

    $m = $s::MAX;
    assertType('100', $m);
    $_ = $m;
}

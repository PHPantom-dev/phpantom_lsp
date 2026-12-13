<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/self_const_infers_literal_type.phpt. See README.md.
//
// self::CONST and parent::CONST expressions resolve to their literal types.
// Integer, string, float, bool, and null constants are all inferred from
// their initializer values, not widened to mixed.

namespace MirSelfConstInfersLiteralType;

use function PHPStan\Testing\assertType;

class Consts {
    const INT_VAL    = 42;
    const STR_VAL    = 'hello';
    const FLOAT_VAL  = 3.14;
    const BOOL_TRUE  = true;
    const BOOL_FALSE = false;
    const NULL_VAL   = null;
    const NEG_INT    = -7;

    public function check(): void {
        $i = self::INT_VAL;
        assertType('42', $i);
        $_ = $i;

        $s = self::STR_VAL;
        assertType("'hello'", $s);
        $_ = $s;

        $f = self::FLOAT_VAL;
        assertType('3.14', $f); // mir says `float`.
        $_ = $f;

        $bt = self::BOOL_TRUE;
        assertType('bool', $bt);
        $_ = $bt;

        $bf = self::BOOL_FALSE;
        assertType('bool', $bf);
        $_ = $bf;

        $n = self::NULL_VAL;
        assertType('null', $n);
        $_ = $n;

        $neg = self::NEG_INT;
        assertType('-7', $neg);
        $_ = $neg;
    }
}

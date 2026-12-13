<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/conditional_return_type_named_arg_reordering.phpt. See README.md.
//
// A conditional return type's (`@return ($x is T ? A : B)`) discriminator
// parameter was resolved by its DECLARED index directly into arg_types
// (built in call-site TEXTUAL order) -- silently reading the wrong
// argument's type whenever a named argument reordered the call. Same bug
// class as the already-fixed positional File/Unserialize sink check, never
// mirrored for conditional returns. Covers all three call sites (function,
// method, static method) since each shares the identical fix.

namespace MirConditionalReturnTypeNamedArgReordering;

use function PHPStan\Testing\assertType;

/**
 * @param bool $flag
 * @param mixed $value
 * @return ($flag is true ? int : string)
 */
function f(bool $flag, $value) {
    throw new \Exception();
}

$r1 = f(value: 'x', flag: true);
assertType('int', $r1);
echo "ok";

class Picker {
    /**
     * @param bool $flag
     * @param mixed $value
     * @return ($flag is true ? int : string)
     */
    public function pick(bool $flag, $value) {
        throw new \Exception();
    }

    /**
     * @param bool $flag
     * @param mixed $value
     * @return ($flag is true ? int : string)
     */
    public static function pickStatic(bool $flag, $value) {
        throw new \Exception();
    }
}

$p = new Picker();
$r2 = $p->pick(value: 'x', flag: true);
assertType('int', $r2);
echo "ok";

$r3 = Picker::pickStatic(value: 'x', flag: true);
assertType('int', $r3);
echo "ok";

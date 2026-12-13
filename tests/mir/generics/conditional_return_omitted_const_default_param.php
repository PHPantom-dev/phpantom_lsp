<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_omitted_const_default_param.phpt. See README.md.
//
// An omitted argument defaulting to `self::CONST` resolves a `$param`
// conditional `@return` on a static method

namespace MirConditionalReturnOmittedConstDefaultParam;

use function PHPStan\Testing\assertType;

final class Box {
    public const STRICT = 1;

    /** @return ($mode is 1 ? int : null) */
    public static function make(int $mode = self::STRICT): ?int { return $mode === 1 ? 1 : null; }
}

$a = Box::make();
assertType('int', $a);
echo $a;

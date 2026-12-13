<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_omitted_int_default.phpt. See README.md.
//
// An omitted argument with an integer default resolves a conditional
// `@return` on that parameter

namespace MirConditionalReturnOmittedIntDefault;

use function PHPStan\Testing\assertType;

/** @return ($b is 1 ? int : null) */
function pick(int $b = 1): ?int { return $b === 1 ? 1 : null; }

$a = pick();
assertType('int', $a);
echo $a;

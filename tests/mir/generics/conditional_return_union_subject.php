<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_union_subject.phpt. See README.md.
//
// A conditional `@return` with a union subject (`$b is 0|1`) resolves for an
// argument inside or outside it

namespace MirConditionalReturnUnionSubject;

use function PHPStan\Testing\assertType;

/** @return ($b is 0|1 ? int : string) */
function pick(int $b) { return $b < 2 ? 1 : ''; }

$a = pick(1);
assertType('int', $a);
echo $a;
$c = pick(2);
assertType('string', $c);
echo $c;

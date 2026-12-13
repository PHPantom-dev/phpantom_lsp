<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_return_infers_from_arg.phpt. See README.md.
//
// G1: identity-style functions return the same type as their template
// argument. @mir-check verifies the inferred return type at each call site.

namespace MirTemplateReturnInfersFromArg;

use function PHPStan\Testing\assertType;

/**
 * @template T
 * @param T $x
 * @return T
 */
function identity($x) { return $x; }

$s = identity("hello");
assertType("'hello'", $s); // mir says `string`.

$i = identity(42);
assertType('42', $i);

$b = identity(true);
assertType('true', $b);

/** @var array<string, int> $arr */
$arr = ['a' => 1];
$a = identity($arr);
assertType('array<string, int>', $a);

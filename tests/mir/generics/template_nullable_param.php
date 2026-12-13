<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_nullable_param.phpt. See README.md.
//
// G1: template combined with null — T|null param and return type correctly
// propagates the concrete type without emitting MixedAssignment.

namespace MirTemplateNullableParam;

use function PHPStan\Testing\assertType;

/**
 * @template T
 * @param T|null $x
 * @return T|null
 */
function maybe($x) { return $x; }

$r = maybe("hello");
assertType("'hello'|null", $r); // mir says `string|null`.

$r2 = maybe(null);
assertType('null', $r2);

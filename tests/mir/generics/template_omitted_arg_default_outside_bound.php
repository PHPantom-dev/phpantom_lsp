<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_omitted_arg_default_outside_bound.phpt. See README.md.
//
// An omitted argument whose default is outside the template's bound leaves T
// at its bound

namespace MirTemplateOmittedArgDefaultOutsideBound;

use function PHPStan\Testing\assertType;

/**
 * @template T of string
 * @param T $key
 * @return T
 */
function one(?string $key = null) { return $key ?? ''; }

$a = one();
assertType('string', $a);
echo $a;

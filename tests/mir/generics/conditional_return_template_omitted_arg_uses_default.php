<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_template_omitted_arg_uses_default.phpt. See README.md.
//
// An omitted `@param T $x = null` binds T to null, so `(T is null ? A : B)`
// resolves to A

namespace MirConditionalReturnTemplateOmittedArgUsesDefault;

use function PHPStan\Testing\assertType;

/**
 * @template T of string|null
 * @param T $key
 * @return (T is null ? int : string)
 */
function pick(?string $key = null): int|string { return $key === null ? 1 : $key; }

$a = pick();
assertType('int', $a);
echo $a;

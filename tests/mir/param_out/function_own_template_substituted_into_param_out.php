<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/function_own_template_substituted_into_param_out.phpt. See README.md.
//
// A plain function's own `@template` bound from its `@param` must also be
// substituted into its own `@param-out` type. The by-ref write-back loop ran
// before the function's inferred template bindings were computed, so a
// generic identity/setter-style function always wrote back the raw
// `TTemplateParam` atom instead of the concrete argument type.

namespace MirFunctionOwnTemplateSubstitutedIntoParamOut;

use function PHPStan\Testing\assertType;

/**
 * @template T
 * @param T $in
 * @param-out T $out
 */
function identity($in, mixed &$out): void {
    $out = $in;
}

identity(42, $result);
assertType('int', $result); // SKIP A `@param-out` naming a template or `static` is not substituted (PHPantom gives nothing)
$_ = $result;

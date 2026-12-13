<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/docblock_callable_param_dollar_inside_parens.phpt. See README.md.
//
// Dollar-named params inside callable/generic type syntax must not be chosen
// as the PHPDoc parameter name. The depth-tracking parser skips $a inside
// callable(int $a) and picks $callback at depth 0.

namespace MirDocblockCallableParamDollarInsideParens;

use function PHPStan\Testing\assertType;

/**
 * @param callable(int $a, string $b): bool $callback The callback to invoke
 * @param string $label The label for $callback
 * @suppress UnusedParam
 */
function run($callback, $label): void {
    assertType('string', $label);
}

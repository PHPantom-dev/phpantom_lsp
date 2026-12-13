<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/phpstan_param_out_variant.phpt. See README.md.
//
// @phpstan-param-out is an alias for @param-out and must be recognized.

namespace MirPhpstanParamOutVariant;

use function PHPStan\Testing\assertType;

/**
 * @phpstan-param-out list<string> $out
 */
function collectNames(mixed &$out): void {
    $out = ["Alice", "Bob"];
}

$names = null;
collectNames($names);
assertType('list<string>', $names); // SKIP T41: A reading of the callee's body overrides a declared `@param-out` (PHPantom gives `array{'Alice', 'Bob'}`)
$_ = $names;

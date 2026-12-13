<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/psalm_param_out_variant.phpt. See README.md.
//
// @psalm-param-out (Psalm's tag) is an alias for @param-out and must be
// recognized and applied identically.

namespace MirPsalmParamOutVariant;

use function PHPStan\Testing\assertType;

/**
 * @psalm-param-out int $count
 */
function countItems(array $items, mixed &$count): void {
    $count = count($items);
}

$n = null;
countItems([1, 2, 3], $n);
assertType('int', $n); // SKIP T41: A reading of the callee's body overrides a declared `@param-out` (PHPantom gives `int<0, max>`)
$_ = $n;

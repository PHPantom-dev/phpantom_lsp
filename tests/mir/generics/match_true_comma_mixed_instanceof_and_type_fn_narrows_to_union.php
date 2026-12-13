<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/match_true_comma_mixed_instanceof_and_type_fn_narrows_to_union.phpt. See README.md.
//
// Comma-separated `match(true)` arm conditions mixing an `instanceof` check
// with a scalar type-check function (`$x instanceof A, is_string($x)`) are
// OR semantics — the arm must narrow $x to A|string, the same as an all-
// instanceof or all-type-fn comma list already does.

namespace MirMatchTrueCommaMixedInstanceofAndTypeFnNarrowsToUnion;

use function PHPStan\Testing\assertType;

class A {}
/**
 * @param A|string|int $x
 */
function bar($x): void {
    match (true) {
        $x instanceof A, is_string($x) => (function () use ($x) {
            assertType('A|string', $x); // SKIP A `match (true)` arm listing several conditions narrows to `never` (PHPantom gives `never`)
            $_ = 1;
        })(),
        default => null,
    };
}

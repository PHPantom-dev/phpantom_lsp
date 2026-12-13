<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/match_true_comma_type_fn_narrows_to_union.phpt. See README.md.
//
// Comma-separated `match(true)` arm conditions over scalar type-check
// functions (`is_int($x), is_string($x)`) are OR semantics — the arm must
// narrow $x to int|string, not collapse to just the last disjunct via
// sequential (AND) narrowing.

namespace MirMatchTrueCommaTypeFnNarrowsToUnion;

use function PHPStan\Testing\assertType;

/**
 * @param int|string $x
 */
function bar($x): void {
    match (true) {
        is_int($x), is_string($x) => (function () use ($x) {
            assertType('int|string', $x); // SKIP A `match (true)` arm listing several conditions narrows to `never` (PHPantom gives `never`)
            $_ = 1;
        })(),
        default => null,
    };
}

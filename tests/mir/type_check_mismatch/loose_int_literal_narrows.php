<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_int_literal_narrows.phpt. See README.md.
//
// `$x == 42` / `!= 42` narrows an int-only-typed variable the same way the
// strict `===`/`!==` sibling does (loose comparison agrees with strict when
// every atom is already int-like). A mixed-category value (e.g. int|string)
// is left unnarrowed — a string like "42" could loosely equal the same value
// in a way strict comparison wouldn't.

namespace MirLooseIntLiteralNarrows;

use function PHPStan\Testing\assertType;

function eqNarrowsToLiteral(int $x): void {
    if ($x == 42) {
        assertType('42', $x);
        $_ = $x;
    }
}

function neqExcludesLiteral(int $x): void {
    if ($x != 42) {
        assertType('int<min, 41>|int<43, max>', $x); // mir says `int`.
        $_ = $x;
    } else {
        assertType('42', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function mixedCategoryNotNarrowed($x): void {
    if ($x == 42) {
        assertType('42|numeric-string', $x); // mir says `int|string`.
        $_ = $x;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/instanceof_narrowing_preserves_bare_template.phpt. See README.md.
//
// FN: narrowing a bare, unresolved template `T` via `instanceof`/`is_a()`/
// `is_subclass_of()` replaced it outright with the checked class, discarding
// the template binding instead of producing `T&Class`. Any later use relying
// on the value still being "generically T" (e.g. returning it from a
// function declared `@return T`) silently degraded to the concrete narrowed
// class. The OR-chain form (`$x instanceof A || $x instanceof B`) has the
// same gap.

namespace MirInstanceofNarrowingPreservesBareTemplate;

use function PHPStan\Testing\assertType;
use ArrayAccess;
use Countable;

/**
 * @template T
 * @param T $x
 */
function narrowsSingle($x): void {
    if ($x instanceof Countable) {
        assertType('T&Countable', $x);
        $_ = 1;
    }
}

/**
 * @template T
 * @param T $x
 */
function narrowsStrictSubclass($x): void {
    if (is_subclass_of($x, 'Countable')) {
        assertType('T&Countable', $x);
        $_ = 1;
    }
}

/**
 * @template T
 * @param T $x
 */
function narrowsOrChain($x): void {
    if ($x instanceof ArrayAccess || $x instanceof Countable) {
        assertType('ArrayAccess&T|Countable&T', $x); // mir says `T&(ArrayAccess|Countable)`; the same type.
        $_ = 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/docblock_var_non_nullable_native_not_widened.phpt. See README.md.
//
// Negative control for the L28 fix: a `@var` docblock type refining a NON-
// nullable native hint must not gain a spurious `|null` — the nullability-
// preserving fix only applies when the native hint itself is nullable.

namespace MirDocblockVarNonNullableNativeNotWidened;

use function PHPStan\Testing\assertType;

class Foo {}

class Box {
    /** @var Foo */
    public Foo $item;
}

function check(Box $b): void {
    assertType('Foo', $b->item);
    $x = $b->item;
}

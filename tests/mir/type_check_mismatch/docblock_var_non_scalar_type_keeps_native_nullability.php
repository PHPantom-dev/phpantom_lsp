<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/docblock_var_non_scalar_type_keeps_native_nullability.phpt. See README.md.
//
// FP-L28: a `@var` docblock type for a non-scalar property that omits
// `|null` must not drop the native hint's own nullability — PHP enforces
// `?Foo` regardless of what the docblock says. Property analogue of the
// fixed param-side E2
// (`docblock_param_non_scalar_type_keeps_native_nullability`).

namespace MirDocblockVarNonScalarTypeKeepsNativeNullability;

use function PHPStan\Testing\assertType;

class Foo {}

class Box {
    /** @var Foo */
    public ?Foo $item = null;
}

function check(Box $b): void {
    assertType('Foo|null', $b->item);
    $x = $b->item;
}

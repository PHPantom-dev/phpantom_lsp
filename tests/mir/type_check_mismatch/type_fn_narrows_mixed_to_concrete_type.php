<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/type_fn_narrows_mixed_to_concrete_type.phpt. See README.md.
//
// is_int()/is_string()/is_float()/is_bool()/is_null()/is_array()/is_scalar()
// guards must narrow a `mixed`-typed value to the concrete checked type, not
// leave it as `mixed` — narrow_to_*() previously kept TMixed atoms unchanged
// via a plain filter() instead of substituting the narrowed concrete type.

namespace MirTypeFnNarrowsMixedToConcreteType;

use function PHPStan\Testing\assertType;

function checkInt(mixed $x): void {
    if (is_int($x)) {
        assertType('int', $x);
        echo $x;
    }
}

function checkString(mixed $x): void {
    if (is_string($x)) {
        assertType('string', $x);
        echo $x;
    }
}

function checkFloat(mixed $x): void {
    if (is_float($x)) {
        assertType('float', $x);
        echo $x;
    }
}

function checkBool(mixed $x): void {
    if (is_bool($x)) {
        assertType('bool', $x);
        echo $x ? "y" : "n";
    }
}

function checkNull(mixed $x): void {
    if (is_null($x)) {
        assertType('null', $x);
        echo "null";
    }
}

function checkArray(mixed $x): void {
    if (is_array($x)) {
        assertType('array<mixed, mixed>', $x);
        echo count($x);
    }
}

function checkScalar(mixed $x): void {
    if (is_scalar($x)) {
        assertType('scalar', $x);
        echo "";
    }
}

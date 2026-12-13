<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/gettype_and_get_debug_type_narrow.phpt. See README.md.
//
// gettype($x) === 'literal' and get_debug_type($x) === 'literal'/Foo::class
// narrow $x the same way is_string()/is_int()/etc and get_class() do.

use function PHPStan\Testing\assertType;

class Foo {}

/** @param int|string $x */
function test_gettype_string(mixed $x): void {
    if (gettype($x) === 'string') {
        assertType('string', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_gettype_integer_reversed(mixed $x): void {
    if ('integer' === gettype($x)) {
        assertType('int', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_gettype_not_string(mixed $x): void {
    if (gettype($x) !== 'string') {
        assertType('int', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_get_debug_type_string(mixed $x): void {
    if (get_debug_type($x) === 'string') {
        assertType('string', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
        $_ = $x;
    }
}

/** @param Foo|string $x */
function test_get_debug_type_class_literal(mixed $x): void {
    if (get_debug_type($x) === 'Foo') {
        assertType('Foo', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|string`)
        $_ = $x;
    }
}

/** @param Foo|string $x */
function test_get_debug_type_class_const(mixed $x): void {
    if (get_debug_type($x) === Foo::class) {
        assertType('Foo', $x);
        $_ = $x;
    }
}

/** @param Foo|string $x */
function test_get_debug_type_class_const_reversed(mixed $x): void {
    if (Foo::class === get_debug_type($x)) {
        assertType('Foo', $x);
        $_ = $x;
    }
}

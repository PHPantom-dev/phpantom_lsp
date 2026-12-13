<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/backslash_qualified_gettype_narrows.phpt. See README.md.
//
// Fully-qualified (leading `\`) get_class()/gettype()/get_debug_type() calls
// narrow exactly like the bare name.

namespace MirBackslashQualifiedGettypeNarrows;

use function PHPStan\Testing\assertType;

class Foo {}

function test_get_class(object $x): void {
    if (\get_class($x) === Foo::class) {
        assertType('Foo', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_gettype(mixed $x): void {
    if (\gettype($x) === 'string') {
        assertType('string', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_gettype_not_string(mixed $x): void {
    if (\gettype($x) !== 'string') {
        assertType('int', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_get_debug_type(mixed $x): void {
    if (\get_debug_type($x) === 'string') {
        assertType('string', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `int|string`)
        $_ = $x;
    }
}

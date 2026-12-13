<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_class_loose_equality_narrows.phpt. See README.md.
//
// `get_class($x) == 'Foo'` / `!= 'Foo'` (loose comparison) narrows like the
// strict `===`/`!==` form already does — class names are never numeric-
// looking strings, so loose comparison agrees with strict here.

use function PHPStan\Testing\assertType;

final class Foo {}
final class Bar {}

function test_loose_equal(Foo|Bar $x): void {
    if (get_class($x) == 'Foo') {
        assertType('Foo', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
        $_ = $x;
    }
}

function test_reversed(Foo|Bar $x): void {
    if ('Foo' == get_class($x)) {
        assertType('Foo', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
        $_ = $x;
    }
}

function test_loose_not_equal(Foo|Bar $x): void {
    if (get_class($x) != 'Foo') {
        assertType('Bar', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
        $_ = $x;
    }
}

function test_dynamic_class_const_loose_equal(Foo|Bar $x): void {
    if ($x::class == 'Foo') {
        assertType('Foo', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
        $_ = $x;
    }
}

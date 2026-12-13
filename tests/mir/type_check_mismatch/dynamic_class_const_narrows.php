<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/dynamic_class_const_narrows.phpt. See README.md.
//
// `$obj::class` (PHP 8 shorthand for get_class($obj)) narrows like
// get_class().

use function PHPStan\Testing\assertType;

final class Foo {}
final class Bar {}

function test_literal(Foo|Bar $x): void {
    if ($x::class === Foo::class) {
        assertType('Foo', $x);
        $_ = $x;
    }
}

function test_literal_string(Foo|Bar $x): void {
    if ($x::class === 'Foo') {
        assertType('Foo', $x); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Foo|Bar`)
        $_ = $x;
    }
}

function test_reversed(Foo|Bar $x): void {
    if (Foo::class === $x::class) {
        assertType('Foo', $x);
        $_ = $x;
    }
}

function test_not_equal(Foo|Bar $x): void {
    if ($x::class !== Foo::class) {
        assertType('Bar', $x);
        $_ = $x;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_narrows_type.phpt. See README.md.
//
// is_a() narrows using instanceof semantics (includes the exact class).
// is_subclass_of() uses strict-subclass semantics (the exact class is
// excluded).

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}
class Baz extends Foo {}

/** @param Foo|Bar|null $obj */
function test_is_a_class_const(mixed $obj): void {
    if (is_a($obj, Foo::class)) {
        assertType('Foo', $obj);
        $_ = $obj;
    }
}

/** @param Foo|Bar|null $obj */
function test_is_a_string(mixed $obj): void {
    if (is_a($obj, 'Foo')) {
        assertType('Foo', $obj);
        $_ = $obj;
    }
}

/** @param Foo|Bar|Baz|null $obj */
function test_is_subclass_of(mixed $obj): void {
    if (is_subclass_of($obj, 'Foo')) {
        // is_subclass_of is a strict check: Foo itself is NOT a subclass of Foo,
        // only Baz (which extends Foo) survives in the true branch.
        assertType('Foo|Baz', $obj); // mir says `Baz`; a value typed `Foo` can be a subclass.
        $_ = $obj;
    }
}

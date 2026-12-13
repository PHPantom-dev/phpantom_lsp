<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/method_exists_preserves_specific_type.phpt. See README.md.
//
// method_exists()/property_exists() true branch keeps the specific object
// class and string atoms instead of collapsing everything to bare object.

namespace MirMethodExistsPreservesSpecificType;

use function PHPStan\Testing\assertType;

class Foo {
    public function bar(): void {}
}

function test_method_exists_keeps_class(Foo $f): void {
    if (method_exists($f, 'bar')) {
        assertType('Foo', $f);
        $_ = $f;
    }
}

function test_property_exists_keeps_class(Foo $f): void {
    if (property_exists($f, 'x')) {
        assertType('Foo', $f);
        $_ = $f;
    }
}

/** @param Foo|class-string<Foo> $x */
function test_method_exists_keeps_class_string(mixed $x): void {
    if (method_exists($x, 'bar')) {
        assertType('Foo|class-string<Foo>', $x);
        $_ = $x;
    }
}

function test_method_exists_mixed_narrows_to_object(mixed $x): void {
    if (method_exists($x, 'bar')) {
        assertType('object|string', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `mixed`; mir says `object`, but a class name passes too)
        $_ = $x;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/dynamic_class_const_prop_receiver_narrows.phpt. See README.md.
//
// `$this->obj::class === Foo::class` must narrow `$this->obj` to `Foo`, the
// same as `get_class($this->obj) === Foo::class` already does — the
// `$obj::class` extractor only ever matched a plain variable on the class
// side, never a property access, so a property receiver fell through
// unnarrowed. Covers both operand orders, the string-literal comparison
// form, and the loose `==` form.

use function PHPStan\Testing\assertType;

class Foo {}

class Box {
    public object $obj;
}

function leftPropClassConst(Box $box): void {
    if ($box->obj::class === Foo::class) {
        assertType('Foo', $box->obj);
        echo "";
    }
}

function rightPropClassConst(Box $box): void {
    if (Foo::class === $box->obj::class) {
        assertType('Foo', $box->obj);
        echo "";
    }
}

function leftPropClassConstStringLiteral(Box $box): void {
    if ($box->obj::class === Foo::class) {
        assertType('Foo', $box->obj);
        echo "";
    }
    if ($box->obj::class === 'Foo') {
        assertType('Foo', $box->obj); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `object`)
        echo "";
    }
}

function loosePropClassConst(Box $box): void {
    if ($box->obj::class == Foo::class) {
        assertType('Foo', $box->obj);
        echo "";
    }
}

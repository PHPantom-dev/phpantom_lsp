<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/dynamic_class_const_static_prop_receiver_narrows.phpt. See README.md.
//
// `self::$prop::class === Foo::class` must narrow `self::$prop` to `Foo`,
// the same as `get_class(self::$prop) === Foo::class` already does — the
// `$obj::class` extractor only handled a plain variable/property on the
// class side, never a static property. Covers both operand orders, the
// string-literal comparison form, and the loose `==` form.

use function PHPStan\Testing\assertType;

class Foo {}

class Container {
    public static ?Foo $prop = null;
}

function leftStaticPropClassConst(): void {
    if (Container::$prop::class === Foo::class) {
        assertType('Foo', Container::$prop);
        echo "";
    }
}

function rightStaticPropClassConst(): void {
    if (Foo::class === Container::$prop::class) {
        assertType('Foo', Container::$prop);
        echo "";
    }
}

function stringLiteralStaticPropClassConst(): void {
    if (Container::$prop::class === 'Foo') {
        assertType('Foo', Container::$prop); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `?Foo`)
        echo "";
    }
    if ('Foo' === Container::$prop::class) {
        assertType('Foo', Container::$prop); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `?Foo`)
        echo "";
    }
}

function looseStaticPropClassConst(): void {
    if (Container::$prop::class == Foo::class) {
        assertType('Foo', Container::$prop);
        echo "";
    }
    if ('Foo' == Container::$prop::class) {
        assertType('Foo', Container::$prop); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `null|Foo`)
        echo "";
    }
}

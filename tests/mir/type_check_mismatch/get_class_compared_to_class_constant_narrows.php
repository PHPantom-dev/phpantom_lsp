<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/get_class_compared_to_class_constant_narrows.phpt. See README.md.
//
// `get_class($x) === Foo::class` must narrow $x to Foo, the same as the
// `get_class($x) === 'Foo'` string-literal form already does — the
// ClassConstAccess branch of the `===`/`!==` narrowing dispatch only ever
// checked extract_var_name on the non-ClassConstAccess side, never
// extract_get_class_arg, so a get_class(...) call on that side (rather than
// a bare variable) fell through unnarrowed.

namespace MirGetClassComparedToClassConstantNarrows;

use function PHPStan\Testing\assertType;

class Foo {}

function leftGetClass(object $x): void {
    if (get_class($x) === Foo::class) {
        assertType('Foo', $x);
        echo "";
    }
}

function rightGetClass(object $x): void {
    if (Foo::class === get_class($x)) {
        assertType('Foo', $x);
        echo "";
    }
}

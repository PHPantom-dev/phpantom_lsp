<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/interface_exists_narrows_class_string_keeps_name.phpt. See README.md.
//
// interface_exists($x) narrowing a known class-string<T> keeps the class
// name, producing interface-string<T> — not a bare, unparameterized
// interface-string that would then fail to satisfy a interface-
// string<T>-typed parameter.

namespace MirInterfaceExistsNarrowsClassStringKeepsName;

use function PHPStan\Testing\assertType;

interface Shape {}

/** @param interface-string<Shape> $x */
function needsShapeIface(string $x): void {}

/** @param class-string<Shape> $className */
function test(string $className): void {
    if (interface_exists($className)) {
        assertType('class-string<Shape>', $className); // mir says `interface-string<Shape>`; PHPantom narrows to `class-string`.
        needsShapeIface($className);
    }
}

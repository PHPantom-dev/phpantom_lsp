<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/class_string_literal_class_still_checked.phpt. See README.md.
//
// class-string<Foo> over a real class still reports undefined members

namespace MirClassStringLiteralClassStillChecked;

use function PHPStan\Testing\assertType;

class Foo {
    public static function make(): static { return new static(); }
}

/** @param class-string<Foo> $c */
function f(string $c): void {
    assertType('class-string<Foo>', $c);
    $c::make();
    $c::missing();
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/assert_template_static_method_resolves_to_bound_class.phpt. See README.md.
//
// A bare `@psalm-assert T $x` on a static method narrows to the bound class.

namespace Vendor;

use function PHPStan\Testing\assertType;

class Animal {}
class Dog extends Animal {}

class Guard {
    /**
     * @template T of object
     * @param mixed $value
     * @param class-string<T> $class
     * @psalm-assert T $value
     */
    public static function assertInstance($value, string $class): void {}
}

function test(mixed $value): void {
    Guard::assertInstance($value, Dog::class);
    assertType('Vendor\\Dog', $value);
    echo "ok";
}

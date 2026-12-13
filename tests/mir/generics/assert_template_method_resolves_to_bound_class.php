<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/assert_template_method_resolves_to_bound_class.phpt. See README.md.
//
// A bare `@psalm-assert T $x` on an instance method narrows to the bound
// class.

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
    public function assertInstance($value, string $class): void {}
}

function test(Guard $g, mixed $value): void {
    $g->assertInstance($value, Dog::class);
    assertType('Vendor\\Dog', $value);
    echo "ok";
}

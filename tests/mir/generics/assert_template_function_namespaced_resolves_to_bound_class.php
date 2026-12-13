<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/assert_template_function_namespaced_resolves_to_bound_class.phpt. See README.md.
//
// A bare `@psalm-assert T $x` on a namespaced function narrows to the class
// bound via class-string<T>, not `Vendor\T`.

namespace Vendor;

use function PHPStan\Testing\assertType;

/**
 * @template T of object
 * @param mixed $value
 * @param class-string<T> $class
 * @psalm-assert T $value
 */
function assertInstance($value, string $class): void {}

class Animal {}
class Dog extends Animal {}

function test(mixed $value): void {
    assertInstance($value, Dog::class);
    assertType('Vendor\\Dog', $value);
    echo "ok";
}

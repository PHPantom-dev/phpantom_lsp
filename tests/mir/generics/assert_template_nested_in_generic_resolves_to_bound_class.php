<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/assert_template_nested_in_generic_resolves_to_bound_class.phpt. See README.md.
//
// A template nested in an asserted type (`list<T>`) is substituted too.

namespace Vendor;

use function PHPStan\Testing\assertType;

class Dog {}

/**
 * @template T of object
 * @param mixed $value
 * @param class-string<T> $class
 * @psalm-assert list<T> $value
 */
function assertListOf($value, string $class): void {}

function test(mixed $value): void {
    assertListOf($value, Dog::class);
    assertType('list<Vendor\\Dog>', $value);
    echo "ok";
}

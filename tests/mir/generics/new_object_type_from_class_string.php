<?php
declare(strict_types=1);
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/new_object_type_from_class_string.phpt. See README.md.
//
// `@return new<TClass>` is an instance of the class the caller passed; an
// unknown class-string gives `object`.

namespace App;

use function PHPStan\Testing\assertType;

function takesImmutable(\DateTimeImmutable $value): void {}

/**
 * @template TClass of string
 * @param TClass $class
 * @return new<TClass>
 */
function instantiate(string $class): object
{
    return new $class();
}

function test(string $class): void
{
    takesImmutable(instantiate(\DateTimeImmutable::class));
    takesImmutable(instantiate(\DateTime::class));
    $unknown = instantiate($class);
    assertType('object', $unknown); // SKIP T58: `new<T>` is not supported (PHPantom gives `new<TClass>`)
    echo $unknown::class;
}

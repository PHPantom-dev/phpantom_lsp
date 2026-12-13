<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/self_syntax_in_namespace.phpt. See README.md.
//
// Inside a namespace, `@psalm-self-out self<U>` and `@psalm-this-out
// static<U>` retype the receiver with the method's own template, instead of
// naming a class `App\self`.

namespace App;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
class Box
{
    /** @param T $value */
    public function __construct(public mixed $value)
    {
    }

    /**
     * @template U
     * @param U $value
     * @psalm-self-out self<U>
     */
    public function replace(mixed $value): void
    {
    }

    /**
     * @template U
     * @param U $value
     * @psalm-this-out static<U>
     */
    public function swap(mixed $value): void
    {
    }
}

function test(): void {
    $box = new Box(1);
    $box->replace('hello');
    assertType('App\\Box<string>', $box);
    $_ = 1;

    $box->swap(1.5);
    assertType('App\\Box<float>', $box);
    $_ = 1;
}

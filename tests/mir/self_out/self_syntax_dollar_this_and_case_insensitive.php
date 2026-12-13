<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/self_syntax_dollar_this_and_case_insensitive.phpt. See README.md.
//
// `$this<U>` is accepted as a synonym for `self<U>` in a self-out
// annotation, and the `self`/`static`/`parent`/`$this` keyword match is
// case-insensitive (PHP's own class-reference keywords are), same as the
// bare `self`/`static` forms already are.

namespace MirSelfSyntaxDollarThisAndCaseInsensitive;

use function PHPStan\Testing\assertType;

/** @template T */
final class Box
{
    /** @param T $value */
    public function __construct(public mixed $value)
    {
    }

    /**
     * @template U
     * @param U $value
     * @psalm-self-out $this<U>
     */
    public function replaceViaThis($value): void
    {
    }

    /**
     * @template U
     * @param U $value
     * @psalm-self-out SELF<U>
     */
    public function replaceViaUppercaseSelf($value): void
    {
    }
}

function test(): void {
    $box = new Box(1);
    $box->replaceViaThis("hello");
    assertType('Box<string>', $box); // SKIP `@psalm-self-out $this<U>` is not read (PHPantom gives `Box<int>`)
    $_ = 1;

    $other = new Box(1);
    $other->replaceViaUppercaseSelf(3.14);
    assertType('Box<float>', $other);
    $_ = 1;
}

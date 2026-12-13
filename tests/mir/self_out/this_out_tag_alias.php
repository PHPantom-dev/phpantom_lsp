<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/this_out_tag_alias.phpt. See README.md.
//
// `@psalm-this-out` is a recognized alias for `@psalm-self-out` (Psalm
// accepts both spellings) and must retype the receiver the same way,
// including preserving a method-level template written as `self<U>`.

namespace MirThisOutTagAlias;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
final class Box
{
    /** @param T $value */
    public function __construct(public mixed $value)
    {
    }

    /**
     * @template U
     * @param U $value
     * @psalm-this-out self<U>
     */
    public function replace($value): void
    {
    }
}

function test(): void {
    $box = new Box(1);
    $box->replace("hello");
    assertType('Box<string>', $box);
    $_ = 1;
}

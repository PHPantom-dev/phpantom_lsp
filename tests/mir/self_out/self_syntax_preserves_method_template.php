<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/self_syntax_preserves_method_template.phpt. See README.md.
//
// `@psalm-self-out self<U>` where `U` is the *method's own* `@template`
// (distinct from the class's own template `T`) must substitute `U` with this
// call's inferred binding — not erase the annotation's `<U>` and reattach
// the receiver's pre-call type params, which would leave the receiver's
// stale class-level binding untouched.

namespace MirSelfSyntaxPreservesMethodTemplate;

use function PHPStan\Testing\assertType;

/**
 * @template T
 */
final class MutableBox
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
    public function replace($value): void
    {
    }
}

function test(): void {
    $box = new MutableBox(1);
    assertType('MutableBox<int>', $box);
    $_ = 1;

    $box->replace("hello");
    assertType('MutableBox<string>', $box);
    $_ = 1;
}

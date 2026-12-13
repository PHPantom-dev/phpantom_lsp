<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/static_syntax_late_bound_with_own_template.phpt. See README.md.
//
// `@psalm-self-out static<T>` on a method reached through `static::` must
// both (a) resolve `static` to the actual late-bound receiver class (a
// subclass), not the declaring class, and (b) substitute `T` with this
// call's inferred argument type — combining the two behaviors the
// `self`/`static`-with-generics sentinel has to get right at once.

namespace MirStaticSyntaxLateBoundWithOwnTemplate;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @param T $value */
    public function __construct($value) {}

    /**
     * @param T $value
     * @psalm-self-out static<T>
     */
    public static function reset($value): void {}
}

class SubBox extends Box {
    public function useReset(): void {
        static::reset("hello");
        assertType('SubBox<string>', $this); // SKIP `@psalm-self-out` on `$this` is not applied through `parent::` or `static::`, and intersects instead of replacing (PHPantom gives `$this(SubBox)`)
        $_ = 1;
    }
}

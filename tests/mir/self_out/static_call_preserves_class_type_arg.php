<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/static_call_preserves_class_type_arg.phpt. See README.md.
//
// @psalm-self-out static<T> on a static:: call keeps the class's own
// inferred type argument, instead of erasing it to a bare, unparameterized
// class.

namespace MirStaticCallPreservesClassTypeArg;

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

    public function useReset(): void {
        static::reset("hello");
        assertType('$this(Box<T>)&static(Box<string>)', $this); // mir says `Box<string>`; `$this` is still the instance the method runs on, so its own type stays beside the new one.
        $_ = 1;
    }
}

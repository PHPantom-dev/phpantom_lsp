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
        assertType('Box<string>', $this); // SKIP A static method does not bind its class's templates from its arguments (PHPantom gives `$this(Box<T>)&static(Box<T>)`)
        $_ = 1;
    }
}

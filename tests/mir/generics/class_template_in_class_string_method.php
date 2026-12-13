<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/class_template_in_class_string_method.phpt. See README.md.
//
// class-string<T> over a class-level template is not resolved as a class in
// any method kind

namespace MirClassTemplateInClassStringMethod;

use function PHPStan\Testing\assertType;

/** @template T */
final class Holder {
    /** @param class-string<T> $c */
    public function call(string $c): void {
        $c::make();
        forward_static_call_array([$c, 'make'], []);
        echo $c::X;
        new $c();
        assertType('class-string<T>', $c);
        $c;
    }

    /** @param class-string<T> $c */
    public static function viaStatic(string $c): void {
        $c::make();
    }

    /**
     * @template U
     * @param class-string<T> $c
     * @param class-string<U> $u
     */
    public function withOwnTemplate(string $c, string $u): void {
        $c::make();
        $u::make();
    }

    /** @param class-string<T> $c */
    public function viaClosure(string $c): \Closure {
        return fn() => $c::make();
    }
}

/** @template T */
trait HolderTrait {
    /** @param class-string<T> $c */
    public function call(string $c): void {
        $c::make();
    }
}

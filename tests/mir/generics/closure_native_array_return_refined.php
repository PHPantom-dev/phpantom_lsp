<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/closure_native_array_return_refined.phpt. See README.md.
//
// A closure's bare native `array` return is refined by its body's array
// type, so a template-bearing constructor infers the precise arg. Non-array
// and non-subtype bodies keep the declared type.

namespace MirClosureNativeArrayReturnRefined;

use function PHPStan\Testing\assertType;

/** @template T */
final class Cached {
    /** @param \Closure(): T $f */
    public function __construct(private \Closure $f) {}
}

/** @return array<non-empty-string, mixed> */
function load(): array { return ['a' => 1]; }

/** @return list<int> */
function ids(): array { return [1]; }

final class Holder {
    /** @var Cached<array<non-empty-string, mixed>> */
    private Cached $c;

    public function arrow(): void {
        $this->c = new Cached(fn(): array => load());
    }

    public function closure(): void {
        $this->c = new Cached(function (): array { return load(); });
    }

    public function inferred(): void {
        $this->c = new Cached(fn() => load());
    }

    public function plain(): void {
        $e = new Cached(fn(): array => load());
        assertType('Cached<array<non-empty-string, mixed>>', $e);
        $f = new Cached(function (): array { return load(); });
        assertType('Cached<array<non-empty-string, mixed>>', $f);
        $a = new Cached(fn(): array => ids());
        assertType('Cached<list<int>>', $a);
        $b = new Cached(fn(): array => [1, 2]);
        assertType('Cached<list{1, 2}>', $b); // mir says `Cached<array>`.
        $d = new Cached(fn(): iterable => ids());
        assertType('Cached<list<int>>', $d); // mir says `Cached<iterable<mixed, mixed>>`; the closure's body, as PHPStan reads it.
    }
}

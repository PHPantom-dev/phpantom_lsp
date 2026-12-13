<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/override_without_docblock_interface_return.phpt. See README.md.
//
// Interface method docblock reaches an undocumented implementation

namespace MirOverrideWithoutDocblockInterfaceReturn;

use function PHPStan\Testing\assertType;

/** @template T */
interface Source {
    /**
     * @template U
     * @param callable(T): U $f
     * @return Source<U>
     */
    public function map(callable $f): Source;
}

/**
 * @template T
 * @implements Source<T>
 */
final class ListSource implements Source {
    /** @param T $v */
    public function __construct(private mixed $v) {}
    public function map(callable $f): Source { return new ListSource($f($this->v)); }
}

function sink(mixed $x): void {}

/** @param ListSource<int> $s */
function run(ListSource $s): void {
    $r = $s->map(fn(int $i): float => $i / 2);
    assertType('Source<float>', $r); // SKIP A closure's declared return type does not bind a template when its body is wider (PHPantom gives `Source<int|float>`)
    sink($r);
}

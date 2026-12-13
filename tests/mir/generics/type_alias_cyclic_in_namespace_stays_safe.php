<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_cyclic_in_namespace_stays_safe.phpt. See README.md.
//
// Cyclic aliases in a namespaced file degrade to mixed rather than expanding
// forever or referencing a phantom class.

namespace App\Models;

use function PHPStan\Testing\assertType;

/**
 * @psalm-type Node = array{value: int, children: array<int, Tree>}
 * @psalm-type Tree = array<int, Node>
 */
final class Graph {
    /** @param Tree $t */
    public function walk(array $t): void {
        assertType('array<int, array{value: int, children: array<int, array<int, array{value: int, children: array<int, mixed>}>>}>', $t); // SKIP T90: Recursive `@phpstan-type` aliases (PHPantom gives `array`)
        echo 1;
    }
}

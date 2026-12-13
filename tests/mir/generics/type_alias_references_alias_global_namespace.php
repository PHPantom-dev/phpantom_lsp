<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_references_alias_global_namespace.phpt. See README.md.
//
// Alias-to-alias expansion in the global namespace (no qualification
// involved).

namespace MirTypeAliasReferencesAliasGlobalNamespace;

use function PHPStan\Testing\assertType;

/**
 * @psalm-type Item = array{id: int}
 * @psalm-type Items = array<int, Item>
 */
final class GlobalBox {
    /** @param Items $items */
    public function items(array $items): void {
        assertType('array<int, array{id: int}>', $items);
        echo 1;
    }
}

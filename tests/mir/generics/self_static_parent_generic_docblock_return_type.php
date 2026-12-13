<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/self_static_parent_generic_docblock_return_type.phpt. See README.md.
//
// `@return self<T>` names the declaring class with the written type
// arguments, so a call through a subclass receiver returns `Collection<int>`
// instead of collapsing to `mixed`.

namespace MirSelfStaticParentGenericDocblockReturnType;

use function PHPStan\Testing\assertType;

/** @template T */
class Collection {
    /** @return self<T> */
    public function identity(): self {
        return $this;
    }
}

class IntCollection extends Collection {}

/** @param IntCollection<int> $c */
function test($c): void {
    $result = $c->identity();
    assertType('Collection<int>', $result);
    $_ = 1;
}

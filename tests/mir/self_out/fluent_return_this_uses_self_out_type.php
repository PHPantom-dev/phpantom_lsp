<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/fluent_return_this_uses_self_out_type.phpt. See README.md.
//
// A fluent `@return $this` method returns the receiver as its `@psalm-this-
// out` leaves it

namespace MirFluentReturnThisUsesSelfOutType;

use function PHPStan\Testing\assertType;

interface ParentNode {}
final class Root implements ParentNode {}

/** @template TParent of ParentNode|null = null */
class Node {
    /**
     * @template TNew of ParentNode|null
     * @param TNew $parent
     * @psalm-this-out static<TNew>
     * @return $this
     */
    public function setParent(?ParentNode $parent): static {
        return $this;
    }

    /** @return TParent */
    public function end(): ?ParentNode {
        return null;
    }
}

/** @param Node<null> $node */
function f(Node $node, Root $root): ParentNode {
    $withParent = $node->setParent($root);
    assertType('Node<Root>', $withParent);
    return $withParent->end();
}

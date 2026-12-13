<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inheritdoc_via_trait.phpt. See README.md.
//
// FALSE POSITIVE reproducer. @inheritdoc on a trait method should inherit
// the interface's @return type so callers receive the correct type.

namespace MirInheritdocViaTrait;

use function PHPStan\Testing\assertType;

class Entity {}

interface EntityFinder {
    /** @return Entity */
    public function findOne(int $id): mixed;
}

trait FinderTrait {
    /** @inheritdoc */
    public function findOne(int $id): mixed {
        return new Entity();
    }
}

class Repository implements EntityFinder {
    use FinderTrait;
}

function test(Repository $repo): void {
    $e = $repo->findOne(1);
    assertType('Entity', $e);
    echo get_class($e);
}

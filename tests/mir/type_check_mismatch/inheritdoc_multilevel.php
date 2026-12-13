<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inheritdoc_multilevel.phpt. See README.md.
//
// FALSE POSITIVE reproducer. @inheritdoc resolution should walk the full
// ancestor chain, so a grandchild with @inheritdoc picks up the
// grandparent's @return type when the intermediate class also has
// @inheritdoc (and no explicit return type).

namespace MirInheritdocMultilevel;

use function PHPStan\Testing\assertType;

class Product {}

abstract class AbstractStore {
    /** @return Product */
    abstract public function get(int $id): mixed;
}

abstract class CachedStore extends AbstractStore {
    /** @inheritdoc */
    public function get(int $id): mixed {
        return new Product();
    }
}

class SqlStore extends CachedStore {
    /** @inheritdoc */
    public function get(int $id): mixed {
        return new Product();
    }
}

function test(SqlStore $store): void {
    $p = $store->get(1);
    assertType('Product', $p);
    echo get_class($p);
}

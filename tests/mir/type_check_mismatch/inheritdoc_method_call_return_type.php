<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inheritdoc_method_call_return_type.phpt. See README.md.
//
// FALSE POSITIVE reproducer. Calling a method annotated @inheritdoc should
// resolve to the parent's declared return type, not mixed. The @mir-check
// below would fail if the return type remained mixed.

namespace MirInheritdocMethodCallReturnType;

use function PHPStan\Testing\assertType;

class User {}

abstract class BaseRepository {
    /** @return User */
    abstract public function find(int $id): mixed;
}

class ConcreteRepository extends BaseRepository {
    /** @inheritdoc */
    public function find(int $id): mixed {
        return new User();
    }
}

function test(ConcreteRepository $repo): void {
    $user = $repo->find(1);
    assertType('User', $user);
    echo get_class($user);
}

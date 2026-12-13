<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/var_annotation_unknown_container.phpt. See README.md.
//
// Regression: @var annotation should narrow variable type even when RHS is
// from an unknown/mixed source

namespace MirVarAnnotationUnknownContainer;

use function PHPStan\Testing\assertType;

class UserRepository {
    public function find(int $id): ?object { return null; }
}
function main(mixed $container): void {
    /** @var UserRepository $repo */
    $repo = $container->get(UserRepository::class);
    assertType('UserRepository', $repo);
    $repo->find(1);
}

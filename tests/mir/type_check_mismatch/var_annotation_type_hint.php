<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/var_annotation_type_hint.phpt. See README.md.
//
// Regression: @var ClassName $var docblock annotation should narrow variable
// type after assignment

namespace MirVarAnnotationTypeHint;

use function PHPStan\Testing\assertType;

class UserRepository {
    public function find(int $id): ?object { return null; }
}
class Container {
    public function get(string $class): mixed { return null; }
}
$container = new Container();
/** @var UserRepository $repo */
$repo = $container->get(UserRepository::class);
assertType('UserRepository', $repo);
$repo->find(1);

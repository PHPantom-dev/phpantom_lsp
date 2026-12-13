<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_return_child_class.phpt. See README.md.
//
// Regression: static return type should resolve to child class when called
// on child

namespace MirStaticReturnChildClass;

use function PHPStan\Testing\assertType;

class Model {
    public static function query(): static { return new static(); }
}
class UserModel extends Model {}
$m = UserModel::query();
assertType('UserModel', $m);
$x = $m;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_return_type_resolution.phpt. See README.md.
//
// Regression: static return type should resolve to the calling class at the
// call site

namespace MirStaticReturnTypeResolution;

use function PHPStan\Testing\assertType;

class Model {
    public static function query(): static { return new static(); }
}
$m = Model::query();
assertType('Model', $m);
$x = $m;

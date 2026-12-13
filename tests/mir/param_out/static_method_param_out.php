<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/static_method_param_out.phpt. See README.md.
//
// @param-out on a static method: the out-type is written back to the
// caller's variable after the static call.

namespace MirStaticMethodParamOut;

use function PHPStan\Testing\assertType;

class Registry {
    /**
     * @param-out array<string, int> $map
     */
    public static function build(array $items, mixed &$map): void {
        $map = array_flip($items);
    }
}

Registry::build(["a", "b", "c"], $result);
assertType('array<string, int>', $result);
$_ = $result;

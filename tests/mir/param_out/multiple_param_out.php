<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/multiple_param_out.phpt. See README.md.
//
// Multiple @param-out annotations on different parameters — each variable
// should receive its declared out-type after the call.

namespace MirMultipleParamOut;

use function PHPStan\Testing\assertType;

/**
 * @param-out string $name
 * @param-out int $age
 */
function unpack(array $data, mixed &$name, mixed &$age): void {
    $name = $data["name"];
    $age = $data["age"];
}

unpack(["name" => "Alice", "age" => 30], $n, $a);
assertType('string', $n);
$_ = $n;
assertType('int', $a);
$_ = $a;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/variable_callable_multi_byref.phpt. See README.md.
//
// Variable callable with multiple by-ref out-params: each argument variable
// gets the correct type written back after the call.

namespace MirVariableCallableMultiByref;

use function PHPStan\Testing\assertType;

$fill = function(string &$a, int &$b): void {
    $a = "hello";
    $b = 42;
};

$fill($s, $n);
assertType('string', $s);
$_ = $s;
assertType('int', $n);
$_ = $n;

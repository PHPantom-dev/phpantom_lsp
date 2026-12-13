<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/variable_callable_closure_byref.phpt. See README.md.
//
// Variable callable (TClosure from closure literal): by-ref param writes the
// declared type back to the caller's variable. No UndefinedVariable on a
// fresh $out.

namespace MirVariableCallableClosureByref;

use function PHPStan\Testing\assertType;

$fn = function(string &$out): void {
    $out = "hello";
};

$fn($result);
assertType('string', $result);
$_ = $result;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/variable_callable_no_undefined_var.phpt. See README.md.
//
// Calling a variable callable with a fresh (undefined) variable passed to a
// by-ref param must not emit UndefinedVariable — the pre-marking runs before
// arg analysis.

namespace MirVariableCallableNoUndefinedVar;

use function PHPStan\Testing\assertType;

$writer = function(int &$x): void { $x = 42; };

// $fresh has never been assigned — should be pre-marked by the by-ref param.
$writer($fresh);
assertType('int', $fresh);
$_ = $fresh;

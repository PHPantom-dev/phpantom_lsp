<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/int_string.phpt. See README.md.
//
// mir-check detects int vs string type mismatch

namespace MirIntString;

use function PHPStan\Testing\assertType;

$x = 5;
assertType('5', $x); // mir says `int`.
$x = "hello";
assertType('"hello"', $x); // mir says `string`.
echo $x;

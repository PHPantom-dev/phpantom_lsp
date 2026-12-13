<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/basic.phpt. See README.md.
//
// mir-check passes when type matches exactly

namespace MirBasic;

use function PHPStan\Testing\assertType;

$x = "hello";
assertType('"hello"', $x); // mir says `string`.
echo $x;

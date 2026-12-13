<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/closure_bind_chained_invoke.phpt. See README.md.
//
// Closure::bind chained with invoke returns correct type (key regression)

namespace MirClosureBindChainedInvoke;

use function PHPStan\Testing\assertType;
use Closure;

class A {
    public function getData(): int { return 123; }
}

class B {}

// Original closure returns int
$closure = function(): int { return 456; };
assertType('Closure(): 456', $closure); // mir says `Closure(): int`.

// Bind to B instance
$bound = Closure::bind($closure, new B());
assertType('?Closure(): 456', $bound); // mir says `Closure(): int|null`.

// If bound succeeds, calling it should return int, not mixed
if ($bound !== null) {
    $result = $bound();
    // This is the KEY regression test: without the fix, $bound() would return mixed
    // because $bound is ?Closure (unparam) and $bound() would extract no type info
    assertType('456', $result); // mir says `int`.
}

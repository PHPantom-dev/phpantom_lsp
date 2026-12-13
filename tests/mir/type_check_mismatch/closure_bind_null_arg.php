<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/closure_bind_null_arg.phpt. See README.md.
//
// Closure::bind with null newThis still preserves return type (unbinds
// closure)

namespace MirClosureBindNullArg;

use function PHPStan\Testing\assertType;
use Closure;

$closure = function(): bool { return true; };
assertType('Closure(): true', $closure); // mir says `Closure(): bool`.

$unbound = Closure::bind($closure, null);
// Even with null $newThis, the return type should be preserved
assertType('?Closure(): true', $unbound); // mir says `Closure(): bool|null`.

if ($unbound) {
    $result = $unbound();
    assertType('true', $result); // mir says `bool`.
}

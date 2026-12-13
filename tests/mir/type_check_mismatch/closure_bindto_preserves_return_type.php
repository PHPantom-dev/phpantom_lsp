<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/closure_bindto_preserves_return_type.phpt. See README.md.
//
// Closure->bindTo preserves return type from original closure

namespace MirClosureBindtoPreservesReturnType;

use function PHPStan\Testing\assertType;
use Closure;

class A {}
class B {}

$closure = function(): int { return 42; };
assertType('Closure(): 42', $closure); // mir says `Closure(): positive-int`.

$bound = $closure->bindTo(new B());
// bindTo() should return Closure(): int|null, not mixed
assertType('?Closure(): 42', $bound); // mir says `Closure(): positive-int|null`.

if ($bound !== null) {
    $result = $bound();
    assertType('42', $result); // mir says `int`.
}

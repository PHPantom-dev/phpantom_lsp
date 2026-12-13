<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/closure_bind_preserves_return_type.phpt. See README.md.
//
// Closure::bind preserves return type from original closure

namespace MirClosureBindPreservesReturnType;

use function PHPStan\Testing\assertType;
use Closure;

class A {}
class B {}

$closure = function(): string { return "hello"; };
assertType('Closure(): "hello"', $closure); // mir says `Closure(): non-empty-string`.

$bound = Closure::bind($closure, new B());
// bound() should return string (or null if bind failed), not mixed
assertType('?Closure(): "hello"', $bound); // mir says `Closure(): non-empty-string|null`.

if ($bound) {
    $result = $bound();
    assertType('"hello"', $result); // mir says `string`.
}

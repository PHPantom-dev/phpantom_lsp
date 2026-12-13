<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/closure_call_method_return.phpt. See README.md.
//
// Closure->call() returns closure return type (not nullable)

namespace MirClosureCallMethodReturn;

use function PHPStan\Testing\assertType;
use Closure;

class C {
    public function name(): string { return "test"; }
}

$closure = function(): array { return ["a", "b"]; };
assertType('Closure(): array{"a", "b"}', $closure); // mir says `Closure(): array`.

$result = $closure->call(new C());
// call() returns the closure's return type directly (not nullable since it executes immediately)
assertType('array{"a", "b"}', $result); // mir says `array`.

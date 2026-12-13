<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/first_class_callable_static_call_resolves_late_static_binding.phpt. See README.md.
//
// FN: `Child::create(...)` (first-class callable syntax on a static call)
// built its closure's return type from the raw, unsubstituted `@return
// static`, never resolving `static`/`self` to the receiver's concrete class
// the way a direct `Child::create()` call already does via
// substitute_static_in_return — so invoking the resulting closure returned
// the wrong (declaring) class.

namespace MirFirstClassCallableStaticCallResolvesLateStaticBinding;

use function PHPStan\Testing\assertType;

class Base {
    /** @return static */
    public static function create(): static {
        return new static();
    }
}
class Child extends Base {}

$fn = Child::create(...);
$obj = $fn();
assertType('Child', $obj);
echo "ok";

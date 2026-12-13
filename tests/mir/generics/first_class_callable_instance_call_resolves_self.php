<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/first_class_callable_instance_call_resolves_self.phpt. See README.md.
//
// FN: `$obj->makeSelf(...)` (first-class callable syntax on an instance
// call) built its closure's return type from the raw, unsubstituted `@return
// static`, the same gap as the static-call-syntax case, via the Method/
// NullsafeMethod arm of build_closure_from_resolved_params.

namespace MirFirstClassCallableInstanceCallResolvesSelf;

use function PHPStan\Testing\assertType;

class Base {
    /** @return static */
    public function makeSelf(): static {
        return new static();
    }
}
class Child extends Base {}

$child = new Child();
$fn = $child->makeSelf(...);
$obj = $fn();
assertType('Child', $obj);
echo "ok";

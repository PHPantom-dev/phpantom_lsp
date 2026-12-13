<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/method_own_template_param_out_instance_call.phpt. See README.md.
//
// A method's own `@template` (not the class's) must be substituted into its
// own `@param-out` type on an instance call, the same way `static_call.rs`
// already does for `Foo::method(...)`. The instance-call write-back loop
// used `effective_params`, whose out_ty deliberately has the method's own
// template name stripped out (so `check_args` can still infer it from the
// arguments), so the method-level template leaked to the caller
// unsubstituted.

namespace MirMethodOwnTemplateParamOutInstanceCall;

use function PHPStan\Testing\assertType;

class Box2 {
    /**
     * @template U
     * @param U $val
     * @param-out U $out
     */
    public function copyInto($val, mixed &$out): void {
        $out = $val;
    }
}

$b = new Box2();
$b->copyInto(42, $result);
assertType('int', $result); // SKIP A `@param-out` naming a template or `static` is not substituted (PHPantom gives nothing)
$_ = $result;

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/template_param_out_binds_receiver_type.phpt. See README.md.
//
// `@param-out T` on a generic class's method must substitute the receiver's
// own bound type param before writing back to the caller's variable, the
// same way a normal `@param T`/`@return T` already does.

namespace MirTemplateParamOutBindsReceiverType;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @param T $seed */
    public function __construct(private $seed) {}

    /**
     * @param-out T $out
     */
    public function fill(mixed &$out): void {
        $out = $this->seed;
    }
}

$box = new Box(42);
$box->fill($result);
assertType('int', $result); // SKIP A `@param-out` naming a template or `static` is not substituted (PHPantom gives nothing)
$_ = $result;

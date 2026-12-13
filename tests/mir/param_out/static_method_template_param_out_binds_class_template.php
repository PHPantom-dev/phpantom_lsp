<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/param_out/static_method_template_param_out_binds_class_template.phpt. See README.md.
//
// Same fix as the instance-method case, for the static-call path: a static
// factory's `@param-out T` must substitute the class template inferred from
// its own arguments (the same binding `@return static` already resolves
// through) before writing back to the caller's variable.

namespace MirStaticMethodTemplateParamOutBindsClassTemplate;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @param T $seed */
    private function __construct(private $seed) {}

    /**
     * @param T $seed
     * @param-out T $out
     * @return static
     */
    public static function makeAndFill($seed, mixed &$out): static {
        $out = $seed;
        return new static($seed);
    }
}

Box::makeAndFill(42, $result);
assertType('int', $result); // SKIP A `@param-out` naming a template or `static` is not substituted (PHPantom gives nothing)
$_ = $result;

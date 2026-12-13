<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/template_return_in_array_shape.phpt. See README.md.
//
// G2: a method-level template param nested inside an `array{...}` shape
// `@param` type is recognized during per-call template-binding inference —
// `substitute_template_params` had no `TKeyedArray` arm, so a template name
// inside a shape leaked through as a bogus, unresolved `TNamedObject` atom
// instead of becoming a real `TTemplateParam`, which
// `infer_template_bindings` requires to recognize an argument position as
// inferrable at all.

namespace MirTemplateReturnInArrayShape;

use function PHPStan\Testing\assertType;

class Box {
    /**
     * @template TKey
     * @param array{0: TKey} $pair
     * @return TKey
     */
    public function first($pair) {
        return $pair[0];
    }
}

$b = new Box();
$k = $b->first([1]);
assertType('1', $k);
$k;

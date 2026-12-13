<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/instanceof_bare_re_extend_chain_binds_type_params.phpt. See README.md.
//
// `project_type_params_onto_subclass`'s implicit-passthrough arity check
// compared the subclass's ancestor-resolved arity against the narrowed
// atom's OWN-declared arity — wrong when the atom itself is a bare re-extend
// hop with no own @template. `MediumBox` (bare `extends Box`) has 0 own
// template params but an ancestor-resolved arity of 1; comparing against
// that 0 always failed the arity match, so `$b instanceof SmallBox` on a
// `MediumBox<int>` receiver dropped the type args entirely instead of
// projecting `SmallBox<int>`.

namespace MirInstanceofBareReExtendChainBindsTypeParams;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @var T */
    private $value;

    /** @return T */
    public function get()
    {
        return $this->value;
    }
}

class MediumBox extends Box {}

class SmallBox extends MediumBox {}

/** @param MediumBox<int> $b */
function narrowsThroughBareChain(Box $b): void {
    if ($b instanceof SmallBox) {
        assertType('SmallBox', $b); // mir says `SmallBox<int>`; `SmallBox` declares no template.
        $item = $b->get();
        assertType('mixed', $item); // mir says `int`; `MediumBox` and `SmallBox` declare no template; PHPStan also gives `mixed`.
        $_ = 1;
    }
}

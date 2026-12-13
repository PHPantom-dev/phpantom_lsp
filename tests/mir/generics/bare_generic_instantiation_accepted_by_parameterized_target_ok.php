<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/bare_generic_instantiation_accepted_by_parameterized_target_ok.phpt. See README.md.
//
// A bare `new Gen()` (nothing to infer the template from) is `Gen<mixed>`,
// so a `Gen<int>` property, parameter or return accepts it — same class, a
// `@extends`-forwarding subclass, and an uninferable constructor argument.

namespace MirBareGenericInstantiationAcceptedByParameterizedTargetOk;

use function PHPStan\Testing\assertType;

/** @template T */
class Gen {
    /** @param T $v */
    public function __construct(public mixed $v = null) {}
}

/**
 * @template T
 * @extends Gen<T>
 */
class Forwarding extends Gen {}

class Holder {
    /** @var Gen<int> */
    public Gen $same;
    /** @var Gen<int> */
    public Gen $sub;

    public function __construct() {
        $this->same = new Gen();
        $this->sub = new Forwarding();
        assertType('Gen<null>', $this->same); // mir says `Gen`; bound from the parameter's default, as PHPStan binds it.
        $x = $this->same;
    }
}

/** @param Gen<int> $g */
function take(Gen $g): void {}

function caller(): void {
    take(new Gen());
    take(new Forwarding());
    $g = new Gen();
    assertType('Gen<null>', $g); // mir says `Gen`; bound from the parameter's default, as PHPStan binds it.
    take($g);
}

/** @return Gen<int> */
function make(): Gen {
    return new Gen();
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/declared_bare_class_ref_ignores_null_template_default.phpt. See README.md.
//
// A bare class reference may hold an instance whose `null`-defaulted
// template is filled, so the default doesn't apply

namespace MirDeclaredBareClassRefIgnoresNullTemplateDefault;

use function PHPStan\Testing\assertType;

interface P {}

/** @template TParent of P|null = null */
class Node implements P {
    /** @return TParent */
    public function end(): ?P { return null; }
}

/** @param Node $n */
function f(P $n): void {
    $p = $n->end();
    assertType('null', $p); // mir says `P|null`; the template's default, as PHPStan reads a bare `Node`.
    echo 1;
}

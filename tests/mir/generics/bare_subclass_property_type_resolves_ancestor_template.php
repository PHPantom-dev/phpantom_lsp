<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/bare_subclass_property_type_resolves_ancestor_template.phpt. See README.md.
//
// A bare subclass that doesn't redeclare @template (`class IntBox extends
// Box {}`) still resolves an inherited `@var T` property through the
// ancestor's template the same way a directly-generic class already does.

namespace MirBareSubclassPropertyTypeResolvesAncestorTemplate;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @var T */
    public $value;
}

class IntBox extends Box {}

function test(): void {
    /** @var IntBox<int> $box */
    $box = new IntBox();
    assertType('int', $box->value);
    $_ = $box->value;
}

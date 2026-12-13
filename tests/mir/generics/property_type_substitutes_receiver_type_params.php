<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/property_type_substitutes_receiver_type_params.phpt. See README.md.
//
// FN: a property declared `@var T` resolved to the bare, unresolved template
// atom T instead of the receiver's actual concrete type param — e.g. `new
// Box(42)` on `class Box { /** @var T */ public $value; }` typed
// `$box->value` as `T`, not `int`. Property-type resolution never
// substituted the receiver's own `type_params` (`Box<int>`'s `T -> int`)
// into the declared property type at all.

namespace MirPropertyTypeSubstitutesReceiverTypeParams;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @var T */
    public $value;

    /** @param T $value */
    public function __construct($value) {
        $this->value = $value;
    }
}

$box = new Box(42);
$v = $box->value;
assertType('int', $v);
echo "ok";

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/bare_class_ref_uses_template_default.phpt. See README.md.
//
// A bare class reference (no explicit `<...>` type args at all, e.g. a plain
// `new Box()` constructor call with nothing to bind T from) never fell back
// to a class template's declared default (`@template T = Default`) — every
// consumer of `build_class_bindings` left T entirely unbound, which
// downstream treated as an unconstrained wildcard (mixed) instead of the
// declared default.

namespace MirBareClassRefUsesTemplateDefault;

use function PHPStan\Testing\assertType;

/** @template T = int */
class Box {
    /** @var T */
    public $value;
}

function test(): void {
    $box = new Box();
    assertType('int', $box->value);
    $_ = $box->value;
}

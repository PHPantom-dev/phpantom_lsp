<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/bare_subclass_extends_fixed_property_type_resolves.phpt. See README.md.
//
// A bare subclass with no receiver-supplied type args at all (`new
// IntBox()`, not `@var IntBox<int>`) still resolves an inherited `@var T`
// property through a `@extends Box<int>`-fixed ancestor template — the own-
// type-args substitution path early-returned the raw property type before
// reaching `inherited_template_bindings` whenever the receiver itself had
// zero args.

namespace MirBareSubclassExtendsFixedPropertyTypeResolves;

use function PHPStan\Testing\assertType;

/** @template T */
class Box {
    /** @var T */
    public $value;
}

/** @extends Box<int> */
class IntBox extends Box {}

function test(): void {
    $box = new IntBox();
    assertType('int', $box->value);
    $_ = $box->value;
}

class PlainBox extends Box {}

function noFixedTemplateStaysRaw(): void {
    // No `@extends` type args to resolve — the property legitimately
    // stays the raw, unsubstituted template.
    $box = new PlainBox();
    assertType('mixed', $box->value); // mir says `T`; an unbound template.
    $_ = $box->value;
}

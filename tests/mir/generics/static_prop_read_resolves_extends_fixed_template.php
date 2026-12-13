<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/static_prop_read_resolves_extends_fixed_template.phpt. See README.md.
//
// Reading a static property (`self::$prop`, `Class::$prop`) resolves an
// inherited `@extends Box<int>`-fixed ancestor template, same as an instance
// property read and the write side already do — the read paths took `p.ty`
// raw with no `inherited_template_bindings` substitution at all.

namespace MirStaticPropReadResolvesExtendsFixedTemplate;

use function PHPStan\Testing\assertType;

/** @template T */
abstract class Box {
    /** @var T */
    protected static $staticValue;
}

/** @extends Box<int> */
final class IntBox extends Box {
    public static function getViaSelf() {
        assertType('int', self::$staticValue);
        $_ = self::$staticValue;
        return self::$staticValue;
    }

    public static function getViaClassName() {
        assertType('int', IntBox::$staticValue);
        $_ = IntBox::$staticValue;
        return IntBox::$staticValue;
    }
}

/** @template T */
abstract class PlainBox {
    /** @var T */
    protected static $staticValue;
}

class NoFixedTemplate extends PlainBox {
    public static function getRaw() {
        // No `@extends` type args to resolve — legitimately stays the raw,
        // unsubstituted template.
        assertType('mixed', self::$staticValue); // mir says `T`; an unbound template.
        $_ = self::$staticValue;
        return self::$staticValue;
    }
}

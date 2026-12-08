<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/attributes/global-initializer-arrays.php. See README.md.

namespace GlobalInitializerArrays;

function beforeDeclarations(): void
{
    assertType('list{1, 1, 0, 1}', LIST_VALUES); // PHPStan says `array{1|4, 1, 1, 1}`; the condition is a constant, so only one arm can run
    assertType('array{flag: 1, null: 1}', KEYED_VALUES); // PHPStan says `array{flag: 1|4, null: 1}`; the condition is a constant, so only one arm can run
    assertType('null', NULLABLE); // PHPStan says `1|null`; the condition is a constant, so only one arm can run
    assertType('0', MAYBE_ZERO); // PHPStan says `0|1`; the condition is a constant, so only one arm can run
}

const CANONICAL = true ? 1 : 4;
const NULLABLE = false ? 1 : null;
const MAYBE_ZERO = false ? 1 : 0;
const FLOAT_ZERO = 0.0;
const LIST_VALUES = [true ? 1 : 4, null ?? 1, true ? 0 : 1, 5.9 % 2.0];
const KEYED_VALUES = ['flag' => true ? 1 : 4, 'null' => null ?? 1];

class Keys
{
    public const UNION = CANONICAL;
    public const EXACT = 5.9 % 2.0;
    public const MAP = ['flag' => CANONICAL];
}

function afterDeclarations(): void
{
    assertType('array{1, 1, 0, 1}', LIST_VALUES);
    assertType('array{flag: 1, null: 1}', KEYED_VALUES);
    assertType('null', NULLABLE);
    assertType('0', MAYBE_ZERO);
    $union = [Keys::UNION => 'maybe one', 1 => 'not necessarily repeated'];
    $exact = [Keys::EXACT => 'one', 1 => 'repeated'];
    $unpack = [...Keys::MAP, 'flag' => 'repeated'];
}

#[\Attribute(NULLABLE ?? 1)] class RemoveNull {}
#[\Attribute(MAYBE_ZERO ?: 1)] class RemoveZero {}
#[\Attribute(FLOAT_ZERO ?: 1)] class RemoveFloatZero {}
#[\Attribute(MAYBE_ZERO ?? 1)] class RetainZero {}
#[\Attribute(NULLABLE ?: 1)] class RemoveNullFromTernary {}
#[\Attribute(((MAYBE_ZERO ?: 1) | 128))] class Repeated {}
#[\Attribute([true ? 1 : 1])] class ArrayIsNotFlags {}

#[RemoveNull, RemoveZero, RemoveFloatZero, RemoveNullFromTernary, Repeated, Repeated]
#[RetainZero, ArrayIsNotFlags]
class Consumer {}

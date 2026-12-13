<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/property_type_check_narrows_receiver_union.phpt. See README.md.
//
// A type check on a property drops the receiver classes whose declared
// property type can never pass it, in both branches.

namespace MirPropertyTypeCheckNarrowsReceiverUnion;

use function PHPStan\Testing\assertType;

final class Str { public string $v = ''; }
final class Num { public int $v = 0; }
final class Any { public mixed $v = null; }

function pick(Str|Num $b): Str {
    if (is_string($b->v)) {
        return $b;
    }
    assertType('Num', $b);
    echo 1;
    throw new \LogicException();
}

function pickNegated(Str|Num $b): Num {
    if (!is_string($b->v)) {
        return $b;
    }
    throw new \LogicException();
}

function keepsUndecidedClass(Str|Num|Any $b): void {
    if (is_int($b->v)) {
        assertType('Num|Any', $b);
        echo 1;
    }
}

function nullableReceiver(Str|Num|null $b): void {
    if (is_int($b?->v)) {
        assertType('Num', $b);
        echo 1;
    }
}

function pickEither(Str|Num $b): Str {
    if ($b->v instanceof \Stringable || is_string($b->v)) {
        return $b;
    }
    throw new \LogicException();
}

function pickEitherTypeFn(Str|Num|Any $b): void {
    if (is_float($b->v) || is_string($b->v)) {
        assertType('Any|Str', $b);
        echo 1;
    }
}

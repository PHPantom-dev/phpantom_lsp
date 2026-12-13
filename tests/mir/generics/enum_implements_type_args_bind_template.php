<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/enum_implements_type_args_bind_template.phpt. See README.md.
//
// An enum's `@implements Interface<ConcreteType>` type args are now
// recognized when inferring a template through the implements chain —
// `EnumDef` had no `implements_type_args` field at all, so this always fell
// back to `mixed`.

namespace MirEnumImplementsTypeArgsBindTemplate;

use function PHPStan\Testing\assertType;

/** @template T */
interface HasColor {}

/** @implements HasColor<string> */
enum Suit implements HasColor {
    case Hearts;
    case Spades;

    public function color(): string {
        return match ($this) {
            self::Hearts => 'red',
            self::Spades => 'black',
        };
    }
}

/**
 * @template T
 * @param HasColor<T> $c
 * @return T
 */
function colorOf(HasColor $c) {
    throw new \Exception();
}

$x = colorOf(Suit::Hearts);
assertType('string', $x);
echo "ok";

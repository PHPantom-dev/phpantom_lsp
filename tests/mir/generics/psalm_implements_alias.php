<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/psalm_implements_alias.phpt. See README.md.
//
// @psalm-implements is recognized as an alias for @implements (the vendor
// prefix was previously only accepted for @phpstan-implements, not @psalm-
// implements).

namespace MirPsalmImplementsAlias;

use function PHPStan\Testing\assertType;

/** @template T */
interface HasColor {}

/** @psalm-implements HasColor<string> */
enum Suit implements HasColor {
    case Hearts;
    case Spades;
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

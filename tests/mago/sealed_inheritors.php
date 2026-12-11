<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/negated_instanceof_drops_sealed_subtypes.php
// and phpstan_sealed_tag_limits_inheritors.php. The `return` Mago checks
// against the declared type became an assertType(). See README.md.
namespace MagoSealedInheritors;

use function PHPStan\Testing\assertType;

/** @inheritors B|C|D */
interface A {}

interface B extends A {}

final class C implements B {}

final class D implements A {}

function only_d(A $a): void
{
    if ($a instanceof B) {
        return;
    }

    assertType('MagoSealedInheritors\D', $a); // SKIP T62: a sealed hierarchy is not narrowed by ruling out its other members
}

/**
 * @phpstan-sealed SealedTagFirst|SealedTagSecond
 */
abstract class SealedTagBase {}

final class SealedTagFirst extends SealedTagBase {}

final class SealedTagSecond extends SealedTagBase {}

function only_second(SealedTagBase $base): void
{
    if ($base instanceof SealedTagFirst) {
        return;
    }

    assertType('MagoSealedInheritors\SealedTagSecond', $base); // SKIP T62: a sealed hierarchy is not narrowed by ruling out its other members
}

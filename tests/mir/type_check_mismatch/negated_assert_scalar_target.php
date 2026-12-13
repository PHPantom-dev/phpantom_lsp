<?php
declare(strict_types=1);
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/negated_assert_scalar_target.phpt. See README.md.
//
// A negated assertion on a scalar type (`@psalm-assert !int`, `@phpstan-
// assert !string`) subtracts it from the argument's type.

namespace MirNegatedAssertScalarTarget;

use function PHPStan\Testing\assertType;

/** @psalm-assert !int $v */
function assertNotInt(mixed $v): void {}

/** @phpstan-assert !string $v */
function assertNotString(mixed $v): void {}

/** @phpstan-assert !array $v */
function assertNotArray(mixed $v): void {}

function takesString(string $s): void {}

function ints(int|string $v): void {
    assertNotInt($v);
    takesString($v);
    assertType('string', $v);
    echo 1;
}

function strings(int|float|string $v): void {
    assertNotString($v);
    assertType('int|float', $v);
    echo 1;
}

/** @param array<int>|bool $v */
function arrays(array|bool $v): void {
    assertNotArray($v);
    assertType('bool', $v);
    echo 1;
}

/** @param positive-int|string $v */
function refined(int|string $v): void {
    assertNotInt($v);
    assertType('string', $v);
    echo 1;
}

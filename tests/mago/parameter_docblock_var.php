<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/parameter_docblock_var.php. Each parameter
// Mago checks through a `return` or an argument became an assertType().
// Left out: the `non-empty-string` cases, which only refine `string`.
// See README.md.
namespace MagoParameterDocblockVar;

use function PHPStan\Testing\assertType;

/** @param list<mixed> $rows */
function emails(array $rows): void
{
    array_map(static function (/** @var array{email: string} */ array $row): string {
        assertType('array{email: string}', $row); // SKIP an inline `@var` on a parameter that is not promoted is not read
        return $row['email'];
    }, $rows);
    assertType('list<string>', array_map(static fn(/** @var array{email: string} */ array $row): string => $row['email'], $rows));
}

/**
 * @template T
 *
 * @return T
 */
function identity(/** @var T */ mixed $value): mixed
{
    return $value;
}

/**
 * @param int $value
 */
function param_wins(/** @var string */ $value): void
{
    assertType('int', $value);
}

function plain(/** not a type */ int $value): void
{
    assertType('int', $value);
}

function named(/** @var array{a: int} $shape */ array $shape): void
{
    assertType('array{a: int}', $shape); // SKIP an inline `@var` on a parameter that is not promoted is not read
}

function other_name(/** @var array{a: int} $rule */ array $shape): void
{
    assertType('array', $shape);
}

function calls(): void
{
    assertType('1', identity(1)); // SKIP an inline `@var` on a parameter that is not promoted is not read
}

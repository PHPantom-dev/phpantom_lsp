<?php
// Ported from Mago (MIT OR Apache-2.0)
// crates/analyzer/tests/cases/issue_275.php. Each `Mago\confirm()` became an
// assertType(). See README.md.
namespace MagoArrayColumnObjects;

use function PHPStan\Testing\assertType;

class Pair
{
    public function __construct(
        public string $key,
        public int $value,
    ) {}
}

/** @param list<Pair> $array */
function value_key(array $array): void
{
    assertType('array<string, int>', array_column($array, 'value', 'key'));
}

/** @param list<Pair> $array */
function no_value_key(array $array): void
{
    assertType('array<string, MagoArrayColumnObjects\Pair>', array_column($array, null, 'key'));
}

/** @param list<Pair> $array */
function no_value_no_key(array $array): void
{
    assertType('list<MagoArrayColumnObjects\Pair>', array_column($array, null));
}

/** @param list<Pair> $array */
function value_no_key(array $array): void
{
    assertType('list<int>', array_column($array, 'value', null));
}

function literal_rows(): void
{
    $v = [new Pair('a', 1)];
    // Mago says `list<int>`. The array is a literal of one row.
    assertType('array{int}', array_column($v, 'value'));
}

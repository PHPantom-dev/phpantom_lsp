<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/benevolent-template-bounds/templates.php. See README.md.

namespace BenevolentTemplateBounds;


/**
 * @template T
 * @param T $value
 * @param T ...$values
 * @return T
 */
function pick(mixed $value, mixed ...$values): mixed
{
    return $value;
}

/**
 * @template T
 * @param T $value
 * @param T $other
 * @return T
 */
function two(mixed $value, mixed $other): mixed
{
    return $value;
}

function takesInt(int $value): void
{
}

function inferred(mixed $a, mixed $b, int $i, float $f, int|string $key): void
{
    assertType('(array|float|int)', pick($a + $b));
    assertType('(array|float|int)', pick($a + $b, $a + $b));
    assertType('(array|float|int)', pick($i, $a + $b));
    assertType('(array|float|int)', two(0, $a + $b));
    assertType('(array|float|int)', two($a + $b, 0));
    assertType('int|string', pick($i, $key));
    assertType('(array|float|int)', max(0, $a + $b));
    assertType('(array|float|int)', min($i, $a + $b));
    assertType('(array|float|int)', max(0, $a + $b, 1));
    assertType('(float|int)', max($f, $a - 1));
}

function passed(mixed $a, mixed $b, int $i, int|string $key): void
{
    takesInt(max(0, $a + $b));
    takesInt(min($i, $a - 1));
    takesInt(pick($i, $a + $b));
    takesInt(pick($i, $key));
}

/** @param list<list<mixed>> $areas */
function columns(array $areas): int
{
    $first = 0;

    foreach ($areas[0] ?? [] as $area) {
        $first = max($first, $area->column + $area->columns);
    }

    return $first;
}

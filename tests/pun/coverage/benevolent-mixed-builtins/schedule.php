<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/benevolent-mixed-builtins/schedule.php. See README.md.

declare(strict_types=1);

namespace BenevolentMixedBuiltins;


function takesInt(int $value): void
{
}

/**
 * @param array<string, mixed> $entry
 * @param list<array<string, mixed>> $rows
 */
function schedule(array $entry, array $rows): string
{
    takesInt(strtotime($entry['start']));
    takesInt(array_sum(array_column($rows, 'minutes')));

    return date('Y-m-d', strtotime($entry['start']) + ($entry['days'] * 86400));
}

/**
 * @param array<string, mixed> $entry
 * @param list<mixed> $values
 * @param non-empty-list<mixed> $nonEmpty
 * @param list<int> $ints
 * @param list<float> $floats
 */
function types(array $entry, array $values, array $nonEmpty, array $ints, array $floats, string $time): void
{
    assertType('(int|false)', strtotime($entry['start']));
    assertType('(float|int)', array_sum($values));
    assertType('(float|int)', array_sum($nonEmpty));
    assertType('(float|int)', array_sum([$entry['a'], $entry['b']]));
    // beside a float, a mixed value sums to a float
    assertType('float', array_sum([$entry['a'], 1.5]));
    // without mixed, the unions stay strict
    assertType('int|false', strtotime($time));
    assertType('int', array_sum($ints));
    assertType('0|float', array_sum($floats));
    takesInt(strtotime($time));
}

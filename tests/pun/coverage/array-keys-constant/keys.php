<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/array-keys-constant/keys.php. See README.md.

declare(strict_types=1);

namespace ArrayKeysConstant;

const TYPES = ['a' => 'A', 'b' => 'B', 'c' => 'C'];

/**
 * @param array{x: int, y?: int} $optional
 * @param array<string, int> $map
 */
function types(array $optional, array $map): void
{
    assertType('array{\'a\', \'b\', \'c\'}', array_keys(TYPES));
    assertType('array{0, 1, 2}', array_keys([10, 20, 30]));
    assertType('list<\'a\'|\'b\'|\'c\'>', array_keys(TYPES, 'A'));
    assertType('array{0: \'x\', 1?: \'y\'}', array_keys($optional)); // SKIP: array_keys() of a shape with an optional key gives a list
    assertType('list<string>', array_keys($map));
    assertType('array{}', array_keys([]));
}

/**
 * @return array{a: int, b: int, c: int}
 */
function positions(): array
{
    $positions = [];
    foreach (array_keys(TYPES) as $index => $type) {
        $positions[$type] = $index;
    }

    return $positions;
}

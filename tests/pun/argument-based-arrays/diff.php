<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/argument-based-arrays/diff.php. See README.md.

declare(strict_types=1);

namespace ArgumentBasedArrays;

/**
 * @param array<int, array<string, mixed>> $rowsById
 * @param list<mixed> $used
 */
function countUnused(array $rowsById, array $used): int
{
    $ids = [];
    foreach ($rowsById as $row) {
        $ids[] = $row['id'];
    }

    $total = 0;
    foreach (array_diff($ids, $used) as $id) {
        $total += count($rowsById[$id]);
    }

    return $total;
}

/**
 * @param list<mixed> $mixed
 * @param list<int> $ints
 * @param non-empty-list<int> $nonEmpty
 * @param array<string, int> $byName
 */
function types(array $mixed, array $ints, array $nonEmpty, array $byName): void
{
    assertType('array<int<0, max>, mixed>', array_diff($mixed, $ints));
    assertType('array<int<0, max>, int>', array_diff($ints, $mixed));
    assertType('array<int<0, max>, mixed>', array_intersect($mixed, $ints));
    assertType('array<int<0, max>, mixed>', array_diff_assoc($mixed, $ints));
    assertType('array<string, int>', array_diff_key($byName, $ints));
    assertType('non-empty-array<int<0, max>, int>', array_unique($nonEmpty));
    assertType('array<int<0, max>, mixed>', array_unique($mixed));
    assertType('array<int<0, max>, int>', array_intersect($nonEmpty, $ints));
    assertType('array<0|1, 1|2>', array_diff([1, 2], [2])); // SKIP: array_diff() keeps a literal array's keys only as their kind
}

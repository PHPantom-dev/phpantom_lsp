<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/array-chunk-returns/returns.php. See README.md.

declare(strict_types=1);

namespace ArrayChunkReturns;

/**
 * @param non-empty-list<int> $rows
 */
function lastChunkSize(array $rows): int
{
    foreach (array_chunk($rows, 2) as $chunk) {
        $size = count($chunk);
    }

    return $size;
}

/**
 * @param list<int> $list
 * @param non-empty-list<int> $nonEmptyList
 * @param array<string, int> $map
 * @param non-empty-array<string, int> $nonEmptyMap
 */
function types(array $list, array $nonEmptyList, array $map, array $nonEmptyMap, bool $preserve): void
{
    assertType('list<non-empty-list<int>>', array_chunk($list, 2));
    assertType('non-empty-list<non-empty-list<int>>', array_chunk($nonEmptyList, 2));
    assertType('non-empty-list<non-empty-array<int<0, max>, int>>', array_chunk($nonEmptyList, 2, true));
    assertType('list<non-empty-list<int>>', array_chunk($map, 2));
    assertType('list<non-empty-array<string, int>>', array_chunk($map, 2, true));
    assertType('non-empty-list<non-empty-list<int>>', array_chunk($nonEmptyMap, 2));
    assertType('non-empty-list<non-empty-array<string, int>>', array_chunk($nonEmptyMap, 2, true));
    assertType('non-empty-list<non-empty-list<int>>', array_chunk($nonEmptyMap, 2, $preserve));
}

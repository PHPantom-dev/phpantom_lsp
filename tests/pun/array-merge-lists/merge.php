<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/array-merge-lists/merge.php. See README.md.

declare(strict_types=1);

namespace App;


final class Groups
{
    /**
     * @param  array<string, list<string>>  $groups
     * @return list<string>
     */
    public function flat(array $groups): array
    {
        return array_merge(...array_values($groups));
    }
}

/**
 * @param array<string, list<string>> $groups
 * @param list<list<int>> $lists
 * @param list<string> $a
 * @param list<int> $b
 * @param array<string, int> $m
 * @param non-empty-list<string> $ne
 * @param array<int, string> $ia
 */
function merges(array $groups, array $lists, array $a, array $b, array $m, array $ne, array $ia): void
{
    assertType('list<string>', array_merge(...array_values($groups)));
    assertType('list<string>', array_merge(...$groups));
    assertType('list<int>', array_merge(...$lists));
    assertType('list<int|string>', array_merge($a, $b));
    assertType('array<int<0, max>|string, int|string>', array_merge($a, $m));
    assertType('list<int|string>', array_merge($ia, $b));
    assertType('list<int|string>', array_merge(...[$a, $b]));
    assertType('list<int>', array_merge([], ...$lists));
}

/**
 * @param list<string> $a
 * @param list<int> $b
 * @return list<string>
 */
function constants(array $a, array $b): array
{
    assertType('list<string>', array_merge($a, []));

    return array_merge($a, ['Extra warning.']);
}

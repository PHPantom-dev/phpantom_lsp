<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/empty-array-identity/ids.php. See README.md.

declare(strict_types=1);

namespace EmptyArrayIdentity;

/**
 * @param array<string, mixed> $defaults
 * @param list<int> $fallback
 * @return array<mixed>
 */
function ids(array $defaults, array $fallback): array
{
    $ids = $defaults['ids'] ?? [];

    if ($ids === []) {
        assertType('array{}', $ids);

        foreach ($fallback as $id) {
            $ids[] = $id;
        }
    }

    return is_array($ids) ? $ids : [];
}

function mixedFalse(mixed $value): mixed
{
    if ($value === []) {
        return null;
    }
    assertType('mixed~array{}', $value);

    return $value;
}

function mixedNotIdentical(mixed $value): mixed
{
    if ($value !== []) {
        assertType('mixed~array{}', $value);

        return $value;
    }
    assertType('array{}', $value);

    return $value;
}

/**
 * @param list<int> $list
 * @return list<int>
 */
function typedList(array $list): array
{
    if ($list === []) {
        assertType('array{}', $list);

        return $list;
    }
    assertType('non-empty-list<int>', $list);

    return $list;
}

/**
 * @param array<string, int>|\Countable $value
 * @return array<string, int>|\Countable
 */
function countable(array|\Countable $value): array|\Countable
{
    if ($value === []) {
        assertType('array{}', $value);
    } else {
        assertType('non-empty-array<string, int>|Countable', $value);
    }
    if (count($value) === 0) {
        assertType('array{}|Countable', $value);
    }

    return $value;
}

/**
 * @param array<string, int>|null $value
 * @return array<string, int>|null
 */
function nullable(?array $value): ?array
{
    if ($value === []) {
        assertType('array{}', $value);
    } else {
        assertType('non-empty-array<string, int>|null', $value);
    }

    return $value;
}

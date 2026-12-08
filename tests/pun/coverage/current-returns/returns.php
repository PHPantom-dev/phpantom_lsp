<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coverage/current-returns/returns.php. See README.md.

declare(strict_types=1);

namespace CurrentReturns;

function report(?int $id): void
{
}

/** @param array<int, int|string> $ids */
function reportSingle(array $ids): void
{
    $ids = array_map('intval', $ids);
    report(count($ids) === 1 ? current($ids) : null);
}

/**
 * @param list<int> $ids
 * @param array{a: int, b?: string} $shape
 * @param array{a?: int} $optional
 * @param array{x: int}|array{y: string} $shapes
 * @param list<int>|non-empty-list<string> $lists
 */
function types(array $ids, array $shape, array $optional, array $shapes, array $lists, object $object): void
{
    assertType('int|false', current($ids));
    if (count($ids) > 0) {
        assertType('int', current($ids));
    }
    if ($ids !== []) {
        assertType('int', current($ids));
    }
    assertType('false', current([]));
    assertType('1|2.5|\'a\'', current([1, 'a', 2.5]));
    assertType('int|string', current($shape));
    assertType('int|false', current($optional));
    assertType('int|string', current($shapes));
    assertType('int|string|false', current($lists));
    assertType('mixed', current($object));
    $maybe = rand(0, 1) === 1 ? [] : [1];
    assertType('1|false', current($maybe));
}

<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/nullsafe-empty/early_return.php. See README.md.

namespace App;

final class Item
{
    /** @var list<string> */
    public array $names = [];

    public ?string $label = null;
}

function nullsafeEmpty(?Item $item, ?int $limit = null): int
{
    if (empty($item?->names)) {
        return 0;
    }

    assertType('App\\Item', $item);
    assertType('non-empty-list<string>', $item->names);
    assertType('int|null', $limit);

    return 1;
}

function nullsafeNotIsset(?Item $item, int $count): int
{
    if (!isset($item?->label)) {
        return 0;
    }

    assertType('string', $item->label);
    assertType('int', $count);

    return 1;
}

function plainEmpty(?Item $item, int $count): int
{
    if ($item === null || empty($item->names)) {
        return 0;
    }

    assertType('non-empty-list<string>', $item->names);
    assertType('int', $count);

    return 1;
}

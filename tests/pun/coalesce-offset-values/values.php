<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/coalesce-offset-values/values.php. See README.md.

declare(strict_types=1);

namespace CoalesceOffsetValues;


final class Box
{
    public function __construct(public string $id) {}
}

final class Boxes
{
    /**
     * @param  list<Box>  $boxes
     * @return array<string, Box>
     */
    public function firstByName(array $boxes): array
    {
        $first = [];

        foreach ($boxes as $box) {
            $first[strtolower($box->id)] ??= $box;
        }

        assertType('array<lowercase-string, CoalesceOffsetValues\\Box>', $first);

        return $first;
    }

    /**
     * @param  list<Box>  $boxes
     * @return list<string>
     */
    public function owners(array $boxes): array
    {
        $owners = [];
        $result = [];

        foreach ($boxes as $box) {
            $result[] = $owners[spl_object_id($box)] ??= $box->id;
        }

        assertType('array<int, string>', $owners);
        assertType('list<string>', $result);

        return $result;
    }

    public function once(Box $box): void
    {
        $seen = [];
        assertType('CoalesceOffsetValues\\Box', $seen[$box->id] ??= $box);
        assertType('non-empty-array<string, CoalesceOffsetValues\\Box>', $seen);
    }
}

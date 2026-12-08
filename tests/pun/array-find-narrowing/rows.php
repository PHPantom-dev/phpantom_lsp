<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/array-find-narrowing/rows.php. See README.md.

declare(strict_types=1);

namespace ArrayFindNarrowing;


final class Rows
{
    /**
     * @param  list<mixed>  $rows
     * @return array<mixed>
     */
    public function row(array $rows): array
    {
        return array_find($rows, static fn (mixed $row): bool => is_array($row)) ?? [];
    }

    /**
     * @param  list<int|string>  $values
     * @param  non-empty-list<int|string>  $some
     * @param  array{1, 'a', null}  $shape
     */
    public function dumps(array $values, array $some, array $shape): void
    {
        assertType('int|null', array_find($values, static fn (int|string $v): bool => is_int($v)));
        assertType('string|null', array_find($values, static function (int|string $v): bool {
            return is_string($v);
        }));
        assertType('int|null', array_find($some, static fn (int|string $v): bool => is_int($v)));
        assertType('int|null', array_find($values, 'is_int'));
        assertType('1|\'a\'', array_find($shape, static fn (mixed $v): bool => $v !== null)); // SKIP: array_find() does not see that the callback holds for the shape's first entry
        assertType('string|null', array_find($values, static fn (int|string $v, int $k): bool => $k > 0 && is_string($v)));
    }
}

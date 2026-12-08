<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/array-pointer-functions/pointers.php. See README.md.

declare(strict_types=1);

namespace ArrayPointerFunctions;


final class Orders
{
    /**
     * @param  list<string>  $columns
     * @return non-empty-list<string>|null
     */
    public function keyed(array $columns): ?array
    {
        return $columns !== [] && end($columns) === 'id' ? $columns : null;
    }

    /** @param list<string> $columns */
    public function pointers(array $columns): void
    {
        if ($columns === []) {
            return;
        }
        end($columns);
        assertType('non-empty-list<string>', $columns);
        reset($columns);
        assertType('non-empty-list<string>', $columns);
        next($columns);
        assertType('non-empty-list<string>', $columns);
        prev($columns);
        assertType('non-empty-list<string>', $columns);
        sort($columns);
        assertType('non-empty-list<string>', $columns);
    }

    /** @param array{a: int, b: string} $row */
    public function shape(array $row): void
    {
        assertType('int|string', end($row));
        assertType('array{a: int, b: string}', $row);
    }
}

<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/array-map-arrays/map.php. See README.md.

declare(strict_types=1);

namespace ArrayMapArrays;


final class MultiArrayMap
{
    /** @return list<string> */
    public function pairs(): array
    {
        $byKey = ['a' => 'x', 'b' => 'y'];

        return array_map(fn (string $value, string $key): string => $key.$value, $byKey, array_keys($byKey));
    }

    /** @return list<string> */
    public function single(): array
    {
        $byKey = ['a' => 'x', 'b' => 'y'];

        return array_map(fn (string $value): string => $value, $byKey);
    }

    /**
     * @param array<string, string> $map
     * @param array<int, string> $sparse
     * @param non-empty-array<string, int> $nonEmpty
     */
    public function types(array $map, array $sparse, array $nonEmpty): void
    {
        assertType('array{a: \'x\', b: \'y\'}', array_map(fn ($v) => $v, ['a' => 'x', 'b' => 'y']));
        assertType('non-empty-list<\'ax\'|\'ay\'|\'bx\'|\'by\'>', array_map(fn ($v, $k) => $k.$v, ['a' => 'x', 'b' => 'y'], array_keys(['a' => 'x', 'b' => 'y'])));
        assertType('list<string>', array_map(fn ($v, $w) => $v.$w, $map, $map));
        assertType('list<string>', array_map(fn ($v, $w) => $v.$w, $sparse, $sparse));
        assertType('list<1>', array_map(fn ($a, $b, $c) => 1, $map, $map, $map));
        assertType('non-empty-list<string>', array_map(fn (int $v, string $w): string => $w, $nonEmpty, $map));
        assertType('list<array{string, string}>', array_map(null, $map, $map));
        assertType('list<array{string|null, string|null}>', array_map(null, $map, $sparse));
        assertType('non-empty-list<array{1|2, 3|4}>', array_map(null, ['a' => 1, 'b' => 2], [3, 4]));
        assertType('non-empty-list<array{1|null, 2|3|null}>', array_map(null, ['a' => 1], [2, 3]));
        assertType('array<string, string>', array_map(null, $map));
        assertType('array<string, string>', array_map(fn ($v) => $v, $map));
        assertType('array<int, string>', array_map(fn ($v) => $v, $sparse));
    }
}

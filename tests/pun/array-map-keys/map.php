<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/array-map-keys/map.php. See README.md.

declare(strict_types=1);

namespace App;


final class Limits
{
    /** @param list<string> $resets */
    public function longest(array $resets): ?int
    {
        $spent = array_filter($resets, static fn (string $seconds, int $window): bool => ctype_digit($seconds) && $window > 0, ARRAY_FILTER_USE_BOTH);

        if ($spent !== []) {

            return max(array_map(intval(...), $spent));
        }

        return null;
    }

    /**
     * @param non-empty-array<string, int> $nonEmpty
     * @param array<string, int> $maybeEmpty
     * @param non-empty-list<int> $list
     */
    public function shapes(array $nonEmpty, array $maybeEmpty, array $list): void
    {
        assertType('non-empty-array<string, bool>', array_map(static fn (int $value): bool => $value > 0, $nonEmpty));
        assertType('array<string, bool>', array_map(static fn (int $value): bool => $value > 0, $maybeEmpty));
        assertType('non-empty-list<bool>', array_map(static fn (int $value): bool => $value > 0, $list));
    }
}

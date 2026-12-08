<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/unpacked-appends/appends.php. See README.md.

declare(strict_types=1);

namespace UnpackedAppends;


final class LoopShift
{
    /**
     * @param  array<string, list<string>>  $tree
     * @return list<string>
     */
    public static function walk(array $tree): array
    {
        $seen = [];
        $pending = ['root'];

        while ($pending !== []) {
            $node = array_shift($pending);
            $seen[] = $node;
            array_unshift($pending, ...($tree[$node] ?? []));
            assertType('list<string>', $pending);
        }

        return $seen;
    }

    /**
     * @param  list<string>  $more
     * @param  non-empty-list<string>  $some
     */
    public static function appends(array $more, array $some, string $one): void
    {
        $a = [];
        array_unshift($a, ...$more);
        assertType('list<string>', $a);

        $b = [];
        array_push($b, ...$more);
        assertType('list<string>', $b);

        $c = [];
        array_push($c, ...$some);

        $d = [];
        array_unshift($d, $one, ...$more);
        assertType('non-empty-list<string>', $d);

        $e = ['x'];
        array_shift($e);
        array_unshift($e, ...$more);
        assertType('list<string>', $e);

        $f = ['x'];
        array_push($f, ...$more);
        assertType('non-empty-list<string>', $f);
    }
}

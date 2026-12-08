<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/range/types.php. See README.md.

namespace Range;


/**
 * @param 0|1 $zeroOrOne
 * @param int<0, 5> $low
 * @param int<3, 9> $high
 * @param numeric-string $numeric
 * @param non-empty-string $nonEmpty
 */
function types(int $a, int $b, float $f, string $s, $zeroOrOne, $low, $high, $numeric, $nonEmpty, int|string $either, mixed $any, bool $flag): void
{
    assertType('array{0, 1, 2, 3}', range(0, 3));
    assertType('array{3, 2, 1, 0}', range(3, 0));
    assertType('array{0, 3, 6, 9}', range(0, 10, 3));
    assertType('array{10, 7, 4, 1}', range(10, 1, -3));
    assertType('array{0.0, 0.25, 0.5, 0.75, 1.0}', range(0, 1, 0.25));
    assertType('array{0.0, 0.3, 0.6, 0.8999999999999999}', range(0, 1, 0.3));
    assertType('array{1.5, 2.5}', range(1.5, 3));
    assertType('array{0, 1, 2, 3}', range(0, 3, 1.0));
    assertType('array{5}', range(5, 5));
    assertType('array{\'a\', \'b\', \'c\', \'d\', \'e\'}', range('a', 'e'));
    assertType('array{\'e\', \'c\', \'a\'}', range('e', 'a', 2));
    assertType('array{\'A\', \'K\', \'U\', \'_\', \'i\', \'s\'}', range('A', 'z', 10));
    assertType('array{\'1\', \'2\', \'3\'}', range('1', '3'));
    assertType('array{10, 11, 12}', range('10', '12'));
    assertType('array{1.5, 2.5}', range('1.5', '3'));
    assertType('array{0, 1, 2, 3}', range('a', 3));
    assertType('array{0}', range(0, 'c'));
    assertType('array{0.0}', range('a', 'c', 1.5));
    assertType('non-empty-list<int<0, 100>>', range(0, 100));
    assertType('non-empty-list<int<0, 1000>>', range(0, 1000, 2));
    assertType('non-empty-list<float>', range(0.0, 100.0, 0.5));
    assertType('array{\'a\', \'b\', \'c\', \'d\', \'e\', \'f\', \'g\', \'h\', \'i\', \'j\', \'k\', \'l\', \'m\', \'n\', \'o\', \'p\', \'q\', \'r\', \'s\', \'t\', \'u\', \'v\', \'w\', \'x\', \'y\', \'z\'}', range('a', 'z'));
    assertType('array{9223372036854775805, 9223372036854775806, 9223372036854775807}', range(PHP_INT_MAX - 2, PHP_INT_MAX)); // PHPStan says `non-empty-list<int<2147483645, 9223372036854775807>>`; PHPantom is more precise here
    assertType('array{0, 1, 2, 3}|array{1, 2, 3}', range($zeroOrOne, 3));
    assertType('array{0, 1, 2}', range(start: 0, end: 2));
    assertType('non-empty-list<int>', range($a, $b));
    assertType('non-empty-list<int>', range(0, $a - 1));
    assertType('non-empty-list<int<0, 9>>', range($low, $high));
    assertType('non-empty-list<int>', range($a, $b, 2));
    assertType('non-empty-list<float>', range($a, $b, 0.5)); // PHPStan says `non-empty-list<float|int>`; a fractional step makes every entry a float
    assertType('non-empty-list<float>', range($f, $f));
    assertType('non-empty-list<float>', range($a, $f)); // PHPStan says `non-empty-list<float|int>`; a float end makes every entry a float
    assertType('non-empty-list<int|float|string>', range($numeric, $numeric)); // PHPStan says `non-empty-list<float|int>`; single-digit numeric strings give a range of characters
    assertType('non-empty-list<int|float|string>', range($s, $s)); // PHPStan says `non-empty-list<string>`; a numeric string gives a range of numbers
    assertType('non-empty-list<int|float|string>', range($nonEmpty, 'z')); // PHPStan says `non-empty-list<string>`; a numeric start gives a range of numbers
    assertType('non-empty-list<(float|int|string)>', range($either, $either));
    assertType('non-empty-list<(float|int|string)>', range($any, $any));
    assertType('non-empty-list<(float|int|string)>', range($flag, 3));
}

function lowest(int $n): int
{
    return min(range(0, $n - 1));
}

function highest(int $a, int $b): int
{
    return max(range($a, $b));
}

function last(int $n): int
{
    foreach (range(1, $n) as $i) {
        $last = $i;
    }

    return $last;
}

function none(int $a, int $b): bool
{
    return range($a, $b) === [];
}

function counted(int $a, int $b): bool
{
    return count(range($a, $b)) > 0;
}

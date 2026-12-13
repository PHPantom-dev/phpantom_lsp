<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_fill_returns_int_keyed_array_of_value_type.phpt. See README.md.
//
// `array_fill` with a possibly-empty count returns `array<int, TValue>` with
// literal values widened, so the filled array is assignable to a typed
// property or parameter and its value type follows the argument.

namespace MirArrayFillReturnsIntKeyedArrayOfValueType;

use function PHPStan\Testing\assertType;

final class Entry {}

final class Table {
    /** @var array<int, Entry|null> */
    private array $buckets;

    public function __construct(int $size = 0) {
        $this->buckets = array_fill(0, $size, null);
    }
}

/** @param array<int, int> $a */
function sum(array $a): int {
    return array_sum($a);
}

function types(int $n): void {
    $unknownCount = array_fill(0, $n, 'x');
    assertType("list<'x'>", $unknownCount); // mir says `array<int, string>`.
    $entries = array_fill(5, $n, new Entry());
    assertType('array<int, Entry>', $entries);
    $counts = array_fill(0, $n, 0);
    assertType('list<0>', $counts); // mir says `array<int, int>`.
    $counts[2] = 7;
    $flags = array_fill(0, $n, false);
    assertType('list<false>', $flags); // mir says `array<int, bool>`.
    echo count($flags);
    echo sum($counts), count($unknownCount), count($entries);
}

function wrongValue(int $n): void {
    sum(array_fill(0, $n, 'x'));
}

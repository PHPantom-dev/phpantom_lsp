<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_literal_dynamic_key_non_empty.phpt. See README.md.
//
// An array literal with a non-literal key falls back to a generic array; any
// non-spread element still makes it non-empty. Only spreads may contribute
// nothing.

namespace MirArrayLiteralDynamicKeyNonEmpty;

use function PHPStan\Testing\assertType;

final class Holder {
    /** @var non-empty-array<string, int> */
    private array $counts;

    public function __construct(string $key) {
        $this->counts = [$key => 1];
    }
}

/** @param list<int> $items */
function literals(string $k, int $i, array $items): void {
    $a = [$k => 1];
    assertType('array<string, 1>', $a); // mir says `non-empty-array<string, 1>`.
    $b = [$k => 1, 'x' => 2];
    assertType('array<string, 1|2>', $b); // mir says `non-empty-array<string, 1|2>`.
    $c = [$i => 'v', ...$items];
    assertType("array<int, 'v'|int>", $c); // mir says `non-empty-array<int, "v"|int>`.
    $d = [...$items, ...$items];
    assertType('list<int>', $d); // mir says `array<int, int>`.
    $_ = [$a, $b, $c, $d];
}

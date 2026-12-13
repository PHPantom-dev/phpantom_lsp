<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/property_array_empty_comparison_narrows.phpt. See README.md.
//
// `$this->prop === []` / `!== []` (and loose `==`/`!=`) narrow a property
// receiver to empty/non-empty the same way a plain variable already does.

namespace MirPropertyArrayEmptyComparisonNarrows;

use function PHPStan\Testing\assertType;

final class Bag {
    /** @var array<int, string> */
    public array $items = [];

    public function strictNotEmpty(): void {
        if ($this->items !== []) {
            assertType('non-empty-array<int, string>', $this->items);
            $_ = 1;
        }
    }

    public function strictEmpty(): void {
        if ($this->items === []) {
            assertType('array{}', $this->items);
            $_ = 1;
        }
    }

    public function looseNotEmpty(): void {
        if ($this->items != []) {
            assertType('non-empty-array<int, string>', $this->items);
            $_ = 1;
        }
    }

    public function reversedOperands(): void {
        if ([] !== $this->items) {
            assertType('non-empty-array<int, string>', $this->items);
            $_ = 1;
        }
    }
}

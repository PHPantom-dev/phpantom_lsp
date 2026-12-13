<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/property_null_coalesce_fallback_comparison_narrows.phpt. See README.md.
//
// `($this->prop ?? FALLBACK) === FALLBACK` narrows `$this->prop` to non-null
// on the false branch, the same way the plain-variable form already does.

namespace MirPropertyNullCoalesceFallbackComparisonNarrows;

use function PHPStan\Testing\assertType;

final class Bag {
    /** @var ?string */
    public ?string $label = null;

    public function narrowsOnFalseBranch(): void {
        if (($this->label ?? 'default') !== 'default') {
            assertType('string', $this->label);
            $_ = 1;
        }
    }

    public function reversedOperands(): void {
        if ('default' !== ($this->label ?? 'default')) {
            assertType('string', $this->label);
            $_ = 1;
        }
    }

    public function trueBranchLeavesNullable(): void {
        if (($this->label ?? 'default') === 'default') {
            assertType('?string', $this->label);
            $_ = 1;
        }
    }
}

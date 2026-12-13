<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_null_coalesce_fallback_comparison_narrows.phpt. See README.md.
//
// `($x ?? FALLBACK) != FALLBACK` (loose comparison) narrows `$x` to non-
// null, the same way the strict `!==` form already does — sound because a
// null $x always coalesces to exactly FALLBACK, so `FALLBACK == FALLBACK` is
// trivially true regardless of loose vs strict.

namespace MirLooseNullCoalesceFallbackComparisonNarrows;

use function PHPStan\Testing\assertType;

function narrowsOnFalseBranchVar(?string $x): void {
    if (($x ?? 'default') != 'default') {
        assertType('string', $x);
        $_ = 1;
    }
}

function reversedOperandsVar(?string $x): void {
    if ('default' != ($x ?? 'default')) {
        assertType('string', $x);
        $_ = 1;
    }
}

function trueBranchLeavesNullableVar(?string $x): void {
    if (($x ?? 'default') == 'default') {
        assertType('?string', $x);
        $_ = 1;
    }
}

final class Bag {
    /** @var ?string */
    public ?string $label = null;

    public function narrowsOnFalseBranchProp(): void {
        if (($this->label ?? 'default') != 'default') {
            assertType('string', $this->label);
            $_ = 1;
        }
    }
}

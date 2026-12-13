<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_bool_int_float_or_chain_false_branch_strips_scalar.phpt. See README.md.
//
// M31: `is_bool($x)||is_int($x)||is_float($x)`'s else-branch over a value
// previously narrowed to include the opaque `scalar` atom (e.g. via a
// `!is_scalar($x)` false-branch merge) never stripped the leftover `TScalar`
// — unlike `is_scalar()`'s own false-branch, which already excludes it.
// Ruling out bool/int/float from a value that's provably one of the four
// scalar kinds must also rule out the still-unresolved `scalar` atom itself.

namespace MirIsBoolIntFloatOrChainFalseBranchStripsScalar;

use function PHPStan\Testing\assertType;

function test(mixed $value): void {
    if (is_string($value)) {
        // $value: string
    } elseif (is_scalar($value)) {
        // $value: scalar
    } else {
        return;
    }
    if (is_bool($value) || is_int($value) || is_float($value)) {
        $value = 'x';
    } else {
        assertType('string', $value);
        echo $value;
    }
}

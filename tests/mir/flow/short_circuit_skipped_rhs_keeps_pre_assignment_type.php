<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/short_circuit_skipped_rhs_keeps_pre_assignment_type.phpt. See README.md.
//
// On the path that short-circuits past `$x = f()`, `$x` keeps the type it
// had before the condition

namespace MirShortCircuitSkippedRhsKeepsPreAssignmentType;

use function PHPStan\Testing\assertType;

function find(string $n): ?string { return $n === '' ? null : $n; }

function andFalse(string $php, bool $a): string {
    if ($a && !$php = find($php)) {
        return '';
    }
    assertType('string', $php);
    return $php;
}

function orTrue(string $php, bool $a): string {
    if ($a || $php = find($php)) {
        assertType('string', $php);
        return $php;
    }
    return '';
}

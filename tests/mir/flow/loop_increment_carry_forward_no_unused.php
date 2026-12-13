<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/loop_increment_carry_forward_no_unused.phpt. See README.md.
//
// Counter increments inside loops carry state into the next iteration and
// must not be reported as unused solely because the final iteration has no
// successor.

namespace MirLoopIncrementCarryForwardNoUnused;

use function PHPStan\Testing\assertType;

/** @param list<string> $lines */
function findPostfix(array $lines, string $needle): int {
    $offset = 1;
    foreach ($lines as $line) {
        if ($line === $needle) {
            return $offset;
        }
        $offset++;
        assertType('int<2, max>', $offset); // mir says `int`.
    }
    return 0;
}

/** @param list<string> $lines */
function findPrefix(array $lines, string $needle): int {
    $offset = 1;
    foreach ($lines as $line) {
        ++$offset;
        if ($line === $needle) {
            return $offset;
        }
        assertType('int<2, max>', $offset); // mir says `int`.
    }
    return 0;
}

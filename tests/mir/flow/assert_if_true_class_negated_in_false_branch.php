<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/assert_if_true_class_negated_in_false_branch.phpt. See README.md.
//
// A class-type `@phpstan-assert-if-true` also removes that class when the
// call is false, and an `-if-false` one when it is true, unless the callee
// states the other branch. Non-class assertions aren't negated.

namespace MirAssertIfTrueClassNegatedInFalseBranch;

use function PHPStan\Testing\assertType;
use stdClass;

class Err {}

/** @phpstan-assert-if-true Err $thing */
function is_err(mixed $thing): bool { return $thing instanceof Err; }

/** @phpstan-assert-if-false Err $thing */
function is_ok(mixed $thing): bool { return !$thing instanceof Err; }

/**
 * @phpstan-assert-if-true Err $thing
 * @phpstan-assert-if-false stdClass|Err $thing
 */
function both(mixed $thing): bool { return $thing instanceof Err; }

/** @phpstan-assert-if-true non-empty-string $s */
function is_filled(mixed $s): bool { return is_string($s) && $s !== '' && $s !== 'x'; }

/** @return stdClass|array|Err */
function fetch() { return []; }

function guarded(): void {
    $r = fetch();
    if (is_err($r)) {
        return;
    }
    assertType('stdClass|array', $r);
    echo 1;
}

function okBranch(): void {
    $r = fetch();
    if (is_ok($r)) {
        assertType('stdClass|array', $r);
        echo 1;
    }
}

function statedFalseBranch(): void {
    $r = fetch();
    if (!both($r)) {
        assertType('stdClass', $r); // mir says `stdClass|Err`; `both()` is false only when the value is not an `Err`, as PHPStan also reads it.
        echo 1;
    }
}

function scalarNotNegated(string $s): void {
    if (!is_filled($s)) {
        assertType('string', $s);
        echo 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/negated_assert_true_literal_target.phpt. See README.md.
//
// `negate_assertion_type` had arms for `TNull`/`TFalse`/named-object atoms
// but none for `TTrue` — `@psalm-assert !true $v` on a `bool` fell to the
// catch-all and left the type unchanged instead of narrowing to `false`.

namespace MirNegatedAssertTrueLiteralTarget;

use function PHPStan\Testing\assertType;

/**
 * @param mixed $v
 * @psalm-assert !true $v
 */
function assertNotTrue($v): void {}

function test(bool $b): void {
    assertNotTrue($b);
    assertType('false', $b);
    echo "ok";
}

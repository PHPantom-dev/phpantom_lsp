<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/coalesce_false_identity_removes_false.phpt. See README.md.
//
// `($x ?? false) !== false` proves `$x` is neither null nor false

namespace MirCoalesceFalseIdentityRemovesFalse;

use function PHPStan\Testing\assertType;

function f(int|false|null $length): int {
    if (false === ($length ?? false)) {
        return 0;
    }
    assertType('int', $length);
    return $length;
}

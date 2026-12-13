<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/dynamic_call_variable_named_like_builtin.phpt. See README.md.
//
// FP: a dynamically-invoked callable variable that happens to share a name
// with a narrowing builtin (`$is_null(...)`) must not be treated as if that
// builtin were actually called. The function-call dispatch used to match
// `ExprKind::Variable` callees too, resolving `$is_null` to the string
// "is_null" (the variable's own identifier, not its runtime value) and
// narrowing `$x` to `null` even though the callable bound to `$is_null` has
// nothing to do with the real `is_null()`.

namespace MirDynamicCallVariableNamedLikeBuiltin;

use function PHPStan\Testing\assertType;

function test_dynamic_call_variable_named_like_builtin(?int $x): void {
    $is_null = fn(mixed $v): bool => true;
    if ($is_null($x)) {
        assertType('?int', $x);
        $_ = $x;
    }
}

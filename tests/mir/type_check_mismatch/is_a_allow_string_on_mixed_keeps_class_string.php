<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_allow_string_on_mixed_keeps_class_string.phpt. See README.md.
//
// `is_a($mixed, X::class, true)` narrows a mixed subject to either an X
// instance or a class-string of X.

namespace MirIsAAllowStringOnMixedKeepsClassString;

use function PHPStan\Testing\assertType;

class JsonResource {}

function allow_string(mixed $x): void {
    if (is_a($x, JsonResource::class, true)) {
        assertType('class-string<JsonResource>|JsonResource', $x);
        $_ = $x;
    }
}

function objects_only(mixed $x): void {
    if (is_a($x, JsonResource::class)) {
        assertType('JsonResource', $x);
        $_ = $x;
    }
}

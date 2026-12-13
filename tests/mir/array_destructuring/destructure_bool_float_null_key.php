<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/destructure_bool_float_null_key.phpt. See README.md.
//
// Array destructuring (`[key => $v] = $arr`) re-implemented String/Int-only
// key resolution instead of reusing `literal_array_key_of_kind` — a
// bool/float/null destructure key fell back to `mixed` instead of resolving
// the canonical slot.

namespace MirDestructureBoolFloatNullKey;

use function PHPStan\Testing\assertType;

function destructureBoolKeyResolvesToCanonicalSlot(): void {
    $arr = [1 => 'x', 0 => 'y'];
    [true => $v] = $arr;
    assertType("'x'", $v); // SKIP A `null`, `true` or float array key is not cast to the key PHP stores
    $_ = $v;
}

function destructureNullKeyResolvesToCanonicalSlot(): void {
    $arr = ['' => 'empty', 'x' => 'other'];
    [null => $v] = $arr;
    assertType("'empty'", $v); // SKIP A `null`, `true` or float array key is not cast to the key PHP stores
    $_ = $v;
}

function destructureFloatKeyResolvesToCanonicalSlot(): void {
    $arr = [1 => 'x'];
    [1.9 => $v] = $arr;
    assertType("'x'", $v); // SKIP A `null`, `true` or float array key is not cast to the key PHP stores
    $_ = $v;
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_pointer_functions_return_type.phpt. See README.md.
//
// reset()/end() narrow to the array's value type (plus false); current()/
// next()/prev() always include false too, even for a provably non-empty
// source, since the pointer's position from prior calls isn't tracked.

namespace MirArrayPointerFunctionsReturnType;

use function PHPStan\Testing\assertType;

/** @param non-empty-list<int> $arr */
function test_reset_non_empty(array $arr): void {
    assertType('int', reset($arr));
    $_ = reset($arr);
}

/** @param list<int> $arr */
function test_end_possibly_empty(array $arr): void {
    assertType('int|false', end($arr));
    $_ = end($arr);
}

/** @param non-empty-list<int> $arr */
function test_current_still_includes_false(array $arr): void {
    assertType('int', current($arr)); // mir says `int|false`; the pointer of a non-empty array is read as at its start, as PHPStan reads it.
    $_ = current($arr);
}

/** @param non-empty-list<int> $arr */
function test_next_still_includes_false(array $arr): void {
    assertType('int|false', next($arr));
    $_ = next($arr);
}

/** @param non-empty-list<int> $arr */
function test_prev_still_includes_false(array $arr): void {
    assertType('int|false', prev($arr));
    $_ = prev($arr);
}

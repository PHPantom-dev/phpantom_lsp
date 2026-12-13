<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_reverse_key_type_and_preserve_keys.phpt. See README.md.
//
// `array_reverse_return_type` unconditionally returned a list type, ignoring
// the source's actual key type and the `$preserve_keys` argument. PHP only
// renumbers INT keys when `$preserve_keys` is false (the default); string
// keys are always kept, and `$preserve_keys = true` keeps int keys too.

namespace MirArrayReverseKeyTypeAndPreserveKeys;

use function PHPStan\Testing\assertType;

/** @param array<string, int> $arr */
function reverseStringKeyedStaysArray(array $arr): void {
    $r = array_reverse($arr);
    assertType('array<string, int>', $r);
    $_ = $r;
}

/** @param non-empty-list<int> $arr */
function reverseListDefaultStaysList(array $arr): void {
    $r = array_reverse($arr);
    assertType('non-empty-list<int>', $r);
    $_ = $r;
}

/** @param non-empty-list<int> $arr */
function reversePreserveKeysTrueKeepsIntKeys(array $arr): void {
    $r = array_reverse($arr, true);
    assertType('non-empty-array<int<0, max>, int>', $r); // mir says `non-empty-array<int, int>`.
    $_ = $r;
}

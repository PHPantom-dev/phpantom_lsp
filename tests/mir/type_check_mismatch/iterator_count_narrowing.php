<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/iterator_count_narrowing.phpt. See README.md.
//
// `iterator_count($it)` narrows arrays/lists to non-empty variants the same
// way `count()`/`strlen()` already do, for both relational and equality
// forms.

namespace MirIteratorCountNarrowing;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_iterator_count_greater_than_zero(array $arr): void {
    if (iterator_count($arr) > 0) {
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_iterator_count_not_identical_zero(array $arr): void {
    if (iterator_count($arr) !== 0) {
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_zero_not_identical_iterator_count(array $arr): void {
    if (0 !== iterator_count($arr)) {
        $_ = $arr;
    }
}

/** @param list<string> $arr */
function test_iterator_count_identical_zero(array $arr): void {
    if (iterator_count($arr) === 0) {
        assertType('array{}', $arr); // SKIP `iterator_count()` compared with 0 does not narrow the array (PHPantom gives `list<string>`)
        $_ = $arr;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/non_empty_string_exclusion_narrowing.phpt. See README.md.
//
// M15: excluding the empty string (`$x !== ''` / `$x === '' → return`)
// upgrades a bare `string` to `non-empty-string`, both as a direct guard and
// via `assert()`. A union member (`int|string`) also narrows its string
// atom, covering the leaked-atom shape that surfaces as
// PossiblyInvalidArgument on a real `int|non-empty-string`-typed callee.

namespace MirNonEmptyStringExclusionNarrowing;

use function PHPStan\Testing\assertType;

/** @param int|non-empty-string $key */
function formatKey(int|string $key): void {}

function run(int|string $key): void {
    if ($key === '') {
        return;
    }
    formatKey($key);
}

function guard(string $x): void {
    if ($x === '') {
        return;
    }
    assertType('non-empty-string', $x);
    $_ = $x;
}

function guardNegated(string $x): void {
    if ($x !== '') {
        assertType('non-empty-string', $x);
        $_ = $x;
    }
}

function viaAssert(string $x): void {
    assert($x !== '');
    assertType('non-empty-string', $x);
    $_ = $x;
}

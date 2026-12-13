<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/getenv_arg_count_dependent.phpt. See README.md.
//
// getenv()'s stub merges two arg-count-dependent overloads into one
// array|string|false union. A non-null $name can only take the string|false
// branch (never the whole-environment array); a bare or null $name can only
// take the array|false branch. Only an unresolvable (e.g. nullable) $name
// falls back to the stub's full union.

namespace MirGetenvArgCountDependent;

use function PHPStan\Testing\assertType;

function test_no_arg(): void {
    $v = getenv();
    assertType('array<string, string>', $v); // mir says `array<string, string>|false`; `getenv()` with no name returns the array and never `false` since PHP 7.1.
    $_ = $v;
}

function test_null_arg(): void {
    $v = getenv(null);
    assertType('array<string, string>', $v); // mir says `array<string, string>|false`; `getenv()` with no name returns the array and never `false` since PHP 7.1.
    $_ = $v;
}

function test_string_arg(string $name): void {
    $v = getenv($name);
    assertType('string|false', $v);
    $_ = $v;
}

function test_string_arg_with_local_only(string $name): void {
    $v = getenv($name, true);
    assertType('string|false', $v);
    $_ = $v;
}

function test_literal_string_arg(): void {
    $v = getenv('FOO');
    assertType('string|false', $v);
    $_ = $v;
}

function test_ambiguous_nullable_arg(?string $name): void {
    $v = getenv($name);
    assertType('array<string, string>|string|false', $v); // mir says `string|array|false`; `getenv()` with no name returns the array and never `false` since PHP 7.1.
    $_ = $v;
}

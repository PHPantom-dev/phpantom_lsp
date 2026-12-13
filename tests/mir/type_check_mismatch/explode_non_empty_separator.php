<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/explode_non_empty_separator.phpt. See README.md.
//
// explode with a non-empty separator always returns non-empty-list<string>.

namespace MirExplodeNonEmptySeparator;

use function PHPStan\Testing\assertType;

function test_literal_separator(): void {
    $parts = explode('/', '/foo/bar');
    assertType('non-empty-list<string>', $parts);
    $_ = $parts;
}

function test_space_separator(): void {
    $parts = explode(' ', 'hello world');
    assertType('non-empty-list<string>', $parts);
    $_ = $parts;
}

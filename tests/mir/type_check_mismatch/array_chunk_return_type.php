<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_chunk_return_type.phpt. See README.md.
//
// array_chunk returns list<list<T>> for default preserve_keys=false; outer
// list is non-empty when source is non-empty.

namespace MirArrayChunkReturnType;

use function PHPStan\Testing\assertType;

/** @param list<string> $arr */
function test_chunk_list_default(array $arr): void {
    $chunks = array_chunk($arr, 3);
    assertType('list<non-empty-list<string>>', $chunks); // mir says `list<list<string>>`.
    $_ = $chunks;
}

/** @param non-empty-list<int> $arr */
function test_chunk_non_empty_source(array $arr): void {
    $chunks = array_chunk($arr, 2);
    assertType('non-empty-list<non-empty-list<int>>', $chunks); // mir says `non-empty-list<list<int>>`.
    $_ = $chunks;
}

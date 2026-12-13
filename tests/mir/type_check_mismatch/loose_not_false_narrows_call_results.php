<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/loose_not_false_narrows_call_results.phpt. See README.md.
//
// strpos()/array_search() compared with loose != false / == false narrow
// like the strict !== false / === false handling; == false stays ambiguous
// (0 == false).

namespace MirLooseNotFalseNarrowsCallResults;

use function PHPStan\Testing\assertType;

function test_strpos_loose_not_false(string $s): void {
    if (strpos($s, 'x') != false) {
        $_ = $s;
    }
}

function test_false_loose_not_strpos(string $s): void {
    if (false != strpos($s, 'x')) {
        $_ = $s;
    }
}

function test_strpos_loose_equal_false_not_narrowed(string $s): void {
    if (strpos($s, 'x') == false) {
        // Ambiguous: could be genuinely not found, or found at offset 0
        // (0 == false loosely) — must not narrow.
        assertType('string', $s);
        $_ = $s;
    }
}

function test_array_search_loose_not_false_narrows_needle(string $mode): void {
    if (array_search($mode, ['read', 'write', 'append']) != false) {
        assertType('string', $mode); // mir says `"read"|"write"|"append"`.
        $_ = $mode;
    }
}

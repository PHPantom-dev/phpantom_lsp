<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/write_through_reference_updates_bound_variable.phpt. See README.md.
//
// Assigning through a `=&` reference changes the type of every variable
// bound to it, or of the array element it is bound to; rebinding the
// reference leaves its old partner alone.

namespace MirWriteThroughReferenceUpdatesBoundVariable;

use function PHPStan\Testing\assertType;

function written(): int {
    $a = 'safe';
    $b =& $a;
    $b = 5;
    assertType('5', $a); // mir says `int`.
    return $a;
}
function rebound(): string {
    $a = 'safe';
    $c = 1;
    $b =& $a;
    $b =& $c;
    $b = 7;
    assertType("'safe'", $a);
    return $a;
}
function element(): array {
    $a = array('x' => 'safe');
    $b =& $a['x'];
    $b = 5;
    assertType('array{x: 5}', $a);
    return $a;
}
function each_row(): array {
    $rows = array('a' => 'safe');
    foreach ($rows as &$row) {
        $row = 5;
    }
    unset($row);
    assertType("array{a: 'safe'|5}", $rows);
    return $rows;
}

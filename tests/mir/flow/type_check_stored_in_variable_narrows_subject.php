<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/type_check_stored_in_variable_narrows_subject.phpt. See README.md.

namespace MirTypeCheckStoredInVariableNarrowsSubject;

use function PHPStan\Testing\assertType;
use stdClass;

function typeFunction(object|string $x): object {
    $is = is_object($x);
    return $is ? $x : new stdClass();
}

function negatedTypeFunction(int|string $x): void {
    $is = \is_string($x);
    if (!$is) {
        assertType('int', $x);
        echo 1;
    }
}

function nullComparison(?int $x, ?int $y): void {
    $notNull = null !== $x;
    if ($notNull) {
        assertType('int', $x);
        echo 1;
    }
    $isNull = $y === null;
    if (!$isNull) {
        assertType('int', $y);
        echo 1;
    }
}

function staleAfterWrite(int|string $x): void {
    $is = is_string($x);
    $x = 1;
    if ($is) {
        assertType('1', $x);
        echo 1;
    }
}

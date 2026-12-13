<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/instanceof_stored_in_variable_narrows_subject.phpt. See README.md.

namespace MirInstanceofStoredInVariableNarrowsSubject;

use function PHPStan\Testing\assertType;

class A {}
class B extends A { public function b(): void {} }

function direct(A $x): ?B {
    $is = $x instanceof B;
    return $is ? $x : null;
}

function negated(A|string $x): void {
    $is = $x instanceof A;
    if (!$is) {
        assertType('string', $x);
        echo 1;
    }
}

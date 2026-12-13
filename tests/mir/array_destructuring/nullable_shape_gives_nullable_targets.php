<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/array_destructuring/nullable_shape_gives_nullable_targets.phpt. See README.md.
//
// Destructuring a nullable shape gives nullable targets.

namespace MirNullableShapeGivesNullableTargets;

use function PHPStan\Testing\assertType;

final class A {}
final class B {}
/** @return array{A, B}|null */
function get(): ?array { return rand(0, 1) ? [new A(), new B()] : null; }

function f(): void {
    [$a, $b] = get();
    assertType('A|null', $a);
    var_dump($a);
    assertType('B|null', $b);
    var_dump($b);
}

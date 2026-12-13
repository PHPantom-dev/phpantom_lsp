<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/switch_fallthrough_type_fn_narrows_to_union.phpt. See README.md.
//
// FP: a `switch(true)` fallthrough over scalar type-check functions
// (`is_int($x)`, `is_string($x)`) must narrow to the union of both, not just
// the last label's type — narrow_instanceof_disjuncts only recognized
// `instanceof` conditions, so this shape fell through to narrowing each
// condition individually (AND semantics), collapsing to the last one.

namespace MirSwitchFallthroughTypeFnNarrowsToUnion;

use function PHPStan\Testing\assertType;

/**
 * @param int|string $x
 */
function bar($x): void {
    switch (true) {
        case is_int($x):
        case is_string($x):
            assertType('int|string', $x);
            $_ = 1;
            break;
    }
}

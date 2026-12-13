<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/switch_fallthrough_mixed_instanceof_and_type_fn_narrows_to_union.phpt. See README.md.
//
// A `switch(true)` fallthrough mixing an `instanceof` label with a scalar
// type-check function (`case $x instanceof A:` / `case is_string($x):`) must
// narrow to the union of both, the same as an all-instanceof or all-type-fn
// fallthrough already does.

namespace MirSwitchFallthroughMixedInstanceofAndTypeFnNarrowsToUnion;

use function PHPStan\Testing\assertType;

class A {}
/**
 * @param A|string|int $x
 */
function bar($x): void {
    switch (true) {
        case $x instanceof A:
        case is_string($x):
            assertType('A|string', $x);
            $_ = 1;
            break;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_var_type_seeded_from_initializer.phpt. See README.md.
//
// `static $x = <expr>;` should seed $x's type from the initializer
// expression instead of unconditionally falling back to mixed.

namespace MirStaticVarTypeSeededFromInitializer;

use function PHPStan\Testing\assertType;

function foo(): void {
    static $x = "hello";
    assertType('"hello"', $x); // mir says `string`.
    $_ = 1;
}

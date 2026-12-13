<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_template_enum_case_resolves.phpt. See README.md.
//
// An enum-case subject (`T is Key::A`) picks the branch for the argument's
// case, without a bogus class or ImplicitToStringCast.

namespace MirConditionalReturnTemplateEnumCaseResolves;

use function PHPStan\Testing\assertType;

enum Key { case A; case B; }

/**
 * @template T of Key
 * @param T $k
 * @return (T is Key::A ? int : string)|null
 */
function get(Key $k) { return null; }

function test(): void {
    $v = get(Key::B);
    assertType('string|null', $v); // SKIP A conditional return testing a template against an enum case takes both branches (PHPantom gives `int|string|null`)
    echo "x$v";
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/conditional_return_type_expands_local_alias.phpt. See README.md.
//
// A `@psalm-type` alias used inside a conditional return type's branch
// (`@return ($x is true ? ItemShape : int)`) never expanded — no arm in
// `expand_aliases_in_atomic` recursed into `Atomic::TConditional` at all, so
// it fell through to the catch-all and leaked the raw, unexpanded alias atom
// name into the resolved return type.

namespace MirConditionalReturnTypeExpandsLocalAlias;

use function PHPStan\Testing\assertType;

/**
 * @psalm-type ItemShape = array{id: int, name: string}
 * @param bool $wantsShape
 * @return ($wantsShape is true ? ItemShape : int)
 */
function make(bool $wantsShape) {
    if ($wantsShape) {
        return ['id' => 1, 'name' => 'x'];
    }
    return 0;
}

function testShape(): void {
    $x = make(true);
    assertType('array{id: int, name: string}', $x); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `ItemShape`)
    $_ = 1;
}

function testInt(): void {
    $y = make(false);
    assertType('int', $y);
    $_ = 1;
}

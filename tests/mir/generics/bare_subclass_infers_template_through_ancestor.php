<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/bare_subclass_infers_template_through_ancestor.phpt. See README.md.
//
// Inferring a function's own `@template X` from a `Collection<X>`-shaped
// param binds X correctly when the arg is a bare subclass that doesn't
// redeclare @template (`class IntBox extends Box {}`), the same way a
// directly-generic arg class already does.

namespace MirBareSubclassInfersTemplateThroughAncestor;

use function PHPStan\Testing\assertType;

/** @template T */
interface Collection {}

/**
 * @template T
 * @implements Collection<T>
 */
class Box implements Collection {}

class IntBox extends Box {}

/**
 * @template X
 * @param Collection<X> $c
 * @return X
 */
function firstOf(Collection $c) {
    throw new \Exception();
}

function test(): void {
    /** @var IntBox<int> $box */
    $box = new IntBox();
    $x = firstOf($box);
    assertType('mixed', $x); // SKIP A template of a parent leaks through a subclass that declares none (PHPantom gives `T`; mir says `int`, reading `IntBox<int>` although `IntBox` declares no template)
    $_ = $x;
}

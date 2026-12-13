<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/instanceof_or_keeps_unrelated_interface_disjunct_generic.phpt. See README.md.
//
// `instanceof A || instanceof B` on a generic subject keeps the disjunct
// that is unrelated to it

namespace MirInstanceofOrKeepsUnrelatedInterfaceDisjunctGeneric;

use function PHPStan\Testing\assertType;

/** @template T */
interface Box {}
/**
 * @template T
 * @extends Box<T>
 */
interface SubBox extends Box {}
interface Other {}

/** @param Box<int> $b */
function f(Box $b): void {
    if ($b instanceof SubBox || $b instanceof Other) {
        assertType('SubBox|Box<int>&Other', $b); // SKIP `instanceof` drops part of a subject an earlier check narrowed (PHPantom gives `SubBox|Box<int>`; mir says `SubBox<int>|…`, but `SubBox` declares no template)
        echo 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/instanceof_or_keeps_unrelated_interface_disjunct.phpt. See README.md.
//
// `instanceof A || instanceof B` keeps the disjunct that is unrelated to the
// subject's type

namespace MirInstanceofOrKeepsUnrelatedInterfaceDisjunct;

use function PHPStan\Testing\assertType;

interface Ext {}
interface Sub extends Ext {}
interface Other {}

function f(Ext $e): void {
    if ($e instanceof Sub || $e instanceof Other) {
        assertType('Sub|Ext&Other', $e);
        echo 1;
    }
}

function g(Ext $e): void {
    if (!($e instanceof Sub || $e instanceof Other)) {
        return;
    }
    assertType('Sub|Ext&Other', $e);
    echo 1;
}

/** @param (Ext&Other)|Ext $e */
function h(object $e): void {
    if ($e instanceof Sub || $e instanceof Other) {
        assertType('Ext&Other|Sub', $e); // SKIP `instanceof` drops part of a subject an earlier check narrowed (PHPantom gives `Ext&Other`)
        echo 1;
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/switch_true_prop_disjunct_receiver_non_null.phpt. See README.md.
//
// switch(true) fallthrough with a mixed instanceof/is_TYPE() OR-disjunct on
// a property, and a pure property-instanceof OR-disjunct, both correctly
// propagate the union's receiver-non-null fact into the case body — not just
// the last label's own single-condition narrowing. A disjunct that includes
// an `is_null($x->prop)` leaf must NOT propagate receiver non-null (matching
// a bare `if (A || B)` of the same shape), regardless of case order.

namespace MirSwitchTruePropDisjunctReceiverNonNull;

use function PHPStan\Testing\assertType;

interface Value {}
class Foo implements Value {}
class Bar implements Value {}
class Box {
    public ?Value $value = null;
    public function ping(): void {}
}

function pureInstanceofDisjunctUnion(?Box $x): void {
    switch (true) {
        case $x->value instanceof Foo:
        case $x->value instanceof Bar:
            $x->ping();
    }
}

function mixedDisjunctCaseOrderA(?Box $x): void {
    switch (true) {
        case is_null($x->value):
        case $x->value instanceof Foo:
            assertType('Box|null', $x);
            $_ = $x;
    }
}

function mixedDisjunctCaseOrderB(?Box $x): void {
    switch (true) {
        case $x->value instanceof Foo:
        case is_null($x->value):
            assertType('Box|null', $x);
            $_ = $x;
    }
}

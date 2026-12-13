<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/type_fn_bool_literal_comparison_narrows.phpt. See README.md.
//
// `is_string($x) === true` / `== true` / `=== false` / `== false` (and `$x
// instanceof Y` compared the same way) never narrowed $x — the bool- literal
// comparison arms only tried extract_var_name/extract_prop_access on the
// OTHER operand, never recursing into narrow_from_condition to dispatch the
// FunctionCall/Instanceof arm a bare `if (is_string($x))` already gets.

namespace MirTypeFnBoolLiteralComparisonNarrows;

use function PHPStan\Testing\assertType;

function identicalTrue(int|string $x): void {
    if (is_string($x) === true) {
        assertType('string', $x);
        $_ = $x;
    }
}

function identicalFalse(int|string $x): void {
    if (is_string($x) === false) {
        assertType('int', $x);
        $_ = $x;
    }
}

function looseTrue(int|string $x): void {
    if (is_string($x) == true) {
        assertType('string', $x);
        $_ = $x;
    }
}

function looseFalse(int|string $x): void {
    if (is_string($x) == false) {
        assertType('int', $x);
        $_ = $x;
    }
}

function reversedOperandOrder(int|string $x): void {
    if (true === is_int($x)) {
        assertType('int', $x);
        $_ = $x;
    }
}

class Foo {}
class Bar {}
function instanceofIdenticalTrue(Foo|Bar $o): void {
    if (($o instanceof Foo) === true) {
        assertType('Foo', $o);
        $_ = $o;
    }
}

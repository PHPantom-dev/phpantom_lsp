<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_allow_string_prop_no_empty_collapse.phpt. See README.md.
//
// is_a($obj->prop, X::class, true)'s allow_string branch must not collapse
// an unrelated-but-still-valid property type to empty; mark_diverges=false
// means "leave untouched", not "narrow to bottom".

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}
class Container {
    public Foo $item;
}
function f(Container $c): void {
    if (is_a($c->item, 'Bar', true)) {
        // Foo and Bar are unrelated concrete classes: no object or string
        // match is possible, but the property must stay Foo, not collapse
        // to an empty/bottom type.
        assertType('never', $c->item); // mir says `Foo`; `Foo` and `Bar` are unrelated classes, so the branch cannot be reached.
        $_ = $c->item;
    }
}

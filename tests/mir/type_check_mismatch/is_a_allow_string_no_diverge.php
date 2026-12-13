<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_allow_string_no_diverge.phpt. See README.md.
//
// is_a($x, 'Foo', true) with $allow_string=true must not narrow a
// string/class-string variable to an object type, and must not mark the true
// or false branch as diverging. String and class-string atoms are valid
// is_a()-true values and must be preserved.

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}

function needs_int(int $i): void {}

/** @param class-string $cls */
function test_class_string_preserved(string $cls): void {
    if (is_a($cls, 'Foo', true)) {
        // $cls is a class-string; the true branch must NOT narrow it away to
        // an object type — it stays a class-string, narrowed to the checked class.
        assertType('class-string<Foo>', $cls);
        $_ = $cls;
    }
}

function test_string_preserved(string $name): void {
    if (is_a($name, 'Foo', true)) {
        // Plain string: may be a class name. Must not be erased to an object
        // type, and the branch must remain reachable.
        assertType('class-string<Foo>', $name); // mir says `string`; as PHPStan narrows it.
        $_ = $name;
    }
}

/** @param Foo|Bar $obj */
function test_object_branch_still_works(mixed $obj): void {
    // For object types, is_a with allow_string still narrows correctly (guard).
    if (is_a($obj, 'Foo', true)) {
        assertType('Foo', $obj);
        $_ = $obj;
    }
}

/** @param Foo $obj */
function test_false_branch_no_false_diverge(Foo $obj): void {
    // With allow_string=true: filter_out removes Foo from Foo (empty),
    // but mark_diverges=false must prevent ctx.diverges from being set.
    // Before fix: mark_diverges=true → diverges → needs_int suppressed.
    // After fix: mark_diverges=false → branch alive → InvalidArgument fires.
    if (!is_a($obj, 'Foo', true)) {
        needs_int($obj);
    }
}

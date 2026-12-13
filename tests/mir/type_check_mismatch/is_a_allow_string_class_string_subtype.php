<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/is_a_allow_string_class_string_subtype.phpt. See README.md.
//
// is_a($x, 'Foo', true) with a class-string<X> atom checks X against Foo: an
// unrelated class-string is dropped in the true branch and dropped from the
// false branch only when it's a provable match, mirroring the object side of
// the same check.

use function PHPStan\Testing\assertType;

class Foo {}
class Bar {}
class Baz extends Foo {}

/** @param class-string<Foo>|class-string<Bar> $cls */
function test_true_branch_drops_unrelated_class_string(string $cls): void {
    if (is_a($cls, 'Foo', true)) {
        assertType('class-string<Foo>', $cls);
        $_ = $cls;
    }
}

/** @param class-string<Baz>|class-string<Bar> $cls */
function test_true_branch_keeps_subclass_string(string $cls): void {
    if (is_a($cls, 'Foo', true)) {
        // Baz extends Foo, so is_a() includes it (instanceof semantics).
        assertType('class-string<Baz>', $cls); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `class-string<Foo>`)
        $_ = $cls;
    }
}

/** @param class-string<Foo>|class-string<Bar> $cls */
function test_false_branch_drops_matching_class_string(string $cls): void {
    if (is_a($cls, 'Foo', true)) {
        // handled above
    } else {
        assertType('class-string<Bar>', $cls);
        $_ = $cls;
    }
}

/** @param class-string $cls */
function test_generic_class_string_narrowed_to_checked_class(string $cls): void {
    // Not erased: narrowed to the checked class.
    if (is_a($cls, 'Foo', true)) {
        assertType('class-string<Foo>', $cls);
        $_ = $cls;
    }
}

/** @param string $name */
function test_generic_string_still_preserved(string $name): void {
    if (is_a($name, 'Foo', true)) {
        assertType('class-string<Foo>', $name); // mir says `string`; as PHPStan narrows it.
        $_ = $name;
    }
}

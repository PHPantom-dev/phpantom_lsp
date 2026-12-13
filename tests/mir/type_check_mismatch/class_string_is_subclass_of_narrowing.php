<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_string_is_subclass_of_narrowing.phpt. See README.md.
//
// is_subclass_of() and is_a(..., true) narrow a class-string to class-
// string<Target>; a class-string<Parent> narrows to the subtype, an
// unrelated class-string<Other> is left alone for interfaces and a bare
// string is not narrowed.

use function PHPStan\Testing\assertType;

interface Contract {}
class Parent_ {}
class Impl extends Parent_ implements Contract {}
class Other {}

/** @param class-string $c */
function bare(string $c): void {
    if (is_subclass_of($c, Contract::class)) {
        assertType('class-string<Contract>', $c);
        $_ = $c;
    }
    if (is_a($c, Contract::class, true)) {
        assertType('class-string<Contract>', $c);
        $_ = $c;
    }
    if (is_subclass_of($c, 'Contract')) {
        assertType('class-string<Contract>', $c);
        $_ = $c;
    }
}

/** @param class-string<Parent_> $c */
function parent_bound(string $c): void {
    if (is_subclass_of($c, Impl::class)) {
        assertType('class-string<Impl>', $c);
        $_ = $c;
    }
    if (is_a($c, Impl::class, true)) {
        assertType('class-string<Impl>', $c); // SKIP T105: Class-name checks narrow only some subjects and spellings (PHPantom gives `Impl|class-string<Impl>`)
        $_ = $c;
    }
}

/** @param class-string<Impl> $c */
function already_narrower(string $c): void {
    if (is_subclass_of($c, Parent_::class)) {
        assertType('class-string<Impl>', $c);
        $_ = $c;
    }
}

function plain_string(string $s): void {
    if (is_a($s, Contract::class, true)) {
        assertType('class-string<Contract>', $s); // mir says `string`; as PHPStan narrows it.
        $_ = $s;
    }
}

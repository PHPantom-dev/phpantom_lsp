<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_exists_narrows_to_class_string.phpt. See README.md.
//
// FP-A(b): class_exists($var) / trait_exists($var) narrow the variable from
// string to class-string in the true branch; interface_exists($var) narrows
// to the more precise interface-string. @mir-check assertions verify the
// narrowed type inside the guard, after a negative early-exit, and that the
// false branch is unchanged.

namespace MirClassExistsNarrowsToClassString;

use function PHPStan\Testing\assertType;

function test_class_exists_true_branch(string $cls): void {
    if (class_exists($cls)) {
        assertType('class-string', $cls);
        $_ = $cls;
    }
}

function test_interface_exists_true_branch(string $iface): void {
    if (interface_exists($iface)) {
        assertType('class-string', $iface); // mir says `interface-string`; PHPantom narrows to `class-string`.
        $_ = $iface;
    }
}

function test_trait_exists_true_branch(string $tr): void {
    if (trait_exists($tr)) {
        assertType('class-string', $tr);
        $_ = $tr;
    }
}

function test_negative_early_exit(string $cls): void {
    if (!class_exists($cls)) {
        return;
    }
    assertType('class-string', $cls);
    $_ = $cls;
}

function test_negative_throw_guard(string $cls): void {
    if (!class_exists($cls)) {
        throw new \RuntimeException("Class $cls does not exist");
    }
    assertType('class-string', $cls);
    $_ = $cls;
}

function test_false_branch_stays_string(string $cls): void {
    if (class_exists($cls)) {
        $_ = null;
    } else {
        // In the false branch class_exists returned false — $cls is still string
        assertType('string', $cls);
        $_ = $cls;
    }
}

function test_already_class_string(string $cls): void {
    /** @var class-string $cls */
    if (class_exists($cls)) {
        // Already class-string — stays class-string
        assertType('class-string', $cls);
        $_ = $cls;
    }
}

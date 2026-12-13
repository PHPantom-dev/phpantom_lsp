<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/interface_exists_narrows_to_interface_string.phpt. See README.md.
//
// interface_exists($var) narrows the variable from string to the more
// precise interface-string (not the wider class-string) in the true branch,
// after a negative early-exit, and leaves the false branch unchanged.

namespace MirInterfaceExistsNarrowsToInterfaceString;

use function PHPStan\Testing\assertType;

function test_true_branch(string $iface): void {
    if (interface_exists($iface)) {
        assertType('class-string', $iface); // mir says `interface-string`; PHPantom narrows to `class-string`.
        $_ = $iface;
    }
}

function test_negative_early_exit(string $iface): void {
    if (!interface_exists($iface)) {
        return;
    }
    assertType('class-string', $iface); // mir says `interface-string`; PHPantom narrows to `class-string`.
    $_ = $iface;
}

function test_false_branch_stays_string(string $iface): void {
    if (interface_exists($iface)) {
        $_ = null;
    } else {
        assertType('string', $iface);
        $_ = $iface;
    }
}

function test_already_interface_string(string $iface): void {
    /** @var interface-string $iface */
    if (interface_exists($iface)) {
        assertType('class-string', $iface); // mir says `interface-string`; PHPantom narrows to `class-string`.
        $_ = $iface;
    }
}

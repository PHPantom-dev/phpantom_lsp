<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/class_exists_family_case_insensitive_and_enum_exists.phpt. See README.md.
//
// class_exists()/interface_exists()/trait_exists() narrow case-insensitively
// (PHP calls are case-insensitive); enum_exists() narrows like
// class_exists().

namespace MirClassExistsFamilyCaseInsensitiveAndEnumExists;

use function PHPStan\Testing\assertType;

function test_class_exists_mixed_case(string $cls): void {
    if (Class_Exists($cls)) {
        assertType('class-string', $cls);
        $_ = $cls;
    }
}

function test_interface_exists_upper_case(string $iface): void {
    if (INTERFACE_EXISTS($iface)) {
        assertType('class-string', $iface); // mir says `interface-string`.
        $_ = $iface;
    }
}

function test_trait_exists_mixed_case(string $tr): void {
    if (Trait_Exists($tr)) {
        assertType('class-string', $tr);
        $_ = $tr;
    }
}

function test_enum_exists_true_branch(string $en): void {
    if (enum_exists($en)) {
        assertType('class-string<UnitEnum>', $en); // mir says `class-string`.
        $_ = $en;
    }
}

function test_enum_exists_mixed_case(string $en): void {
    if (Enum_Exists($en)) {
        assertType('class-string<UnitEnum>', $en); // mir says `class-string`.
        $_ = $en;
    }
}

function test_enum_exists_false_branch_stays_string(string $en): void {
    if (enum_exists($en)) {
        $_ = null;
    } else {
        assertType('string', $en);
        $_ = $en;
    }
}

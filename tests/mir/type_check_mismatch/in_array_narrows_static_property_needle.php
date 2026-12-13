<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_narrows_static_property_needle.phpt. See README.md.
//
// `in_array($needle, [...])` narrows a static-property needle like its
// var/instance-property counterparts already do, both true and false
// branches.

namespace MirInArrayNarrowsStaticPropertyNeedle;

use function PHPStan\Testing\assertType;

class Container {
    /** @var 'a'|'b'|'c'|'d' */
    private static string $status = 'a';

    // Positive (true branch): narrows away 'd'.
    public static function testTrue(): void {
        if (in_array(self::$status, ['a', 'b', 'c'], true)) {
            assertType("'a'|'b'|'c'", self::$status);
            $_ = self::$status;
        }
    }

    // Positive (false branch): excludes the matched literals, leaving 'a'.
    public static function testFalse(): void {
        if (!in_array(self::$status, ['b', 'c', 'd'], true)) {
            assertType("'a'", self::$status);
            $_ = self::$status;
        }
    }
}

<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_narrows_via_static_property_haystack.phpt. See README.md.
//
// `in_array($x, self::$ALLOWED, true)` narrows `$x` when the haystack is a
// static-property array, mirroring the literal-array and instance-property
// haystack cases already supported.

namespace MirInArrayNarrowsViaStaticPropertyHaystack;

use function PHPStan\Testing\assertType;

class Container {
    /** @var array{0: 'a', 1: 'b', 2: 'c'} */
    private static array $allowed = ['a', 'b', 'c'];

    public static function test(string $x): string {
        if (in_array($x, self::$allowed, true)) {
            assertType("'a'|'b'|'c'", $x);
            $_ = $x;
            return $x;
        }
        return '';
    }
}

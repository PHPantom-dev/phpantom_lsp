<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/static_property_read_has_declared_type.phpt. See README.md.
//
// Reading a static property (`self::$prop`, `Class::$prop`) must use its
// declared type instead of unconditionally returning `mixed` —
// analyze_static_property_access previously ignored the property's type
// entirely. Also covers the companion narrowing gap this fix would otherwise
// expose: an assignment inside a null-check guard (the classic lazy-init
// pattern) must be reflected in later reads of the same static property.

namespace MirStaticPropertyReadHasDeclaredType;

use function PHPStan\Testing\assertType;

class Counter {
    public static int $count = 0;

    public static function get(): int {
        $x = self::$count;
        assertType('int', $x);
        return $x;
    }
}

class MimeTypes {}
class MimeType {
    /** @var MimeTypes|null */
    private static $mime;

    public static function getMimeTypes(): MimeTypes {
        if (self::$mime === null) {
            self::$mime = new MimeTypes();
        }
        return self::$mime;
    }
}

function useCounter(): int {
    return Counter::$count;
}

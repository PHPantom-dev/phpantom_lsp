<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/const_concat_non_empty.phpt. See README.md.
//
// A class constant initialised by a concatenation is non-empty when either
// operand is a non-empty literal, even if the other operand cannot be
// resolved at collection time.

namespace MirConstConcatNonEmpty;

use function PHPStan\Testing\assertType;

interface HasSeparator {
    const SEPARATOR = '-';
}

class Keys {
    const PREFIX = 'k';
    const DOTTED = self::PREFIX . '.';
    const string TYPED = self::PREFIX . ':';
    const FROM_FUNCTION_LEFT = PHP_EOL . 'x';
    const FROM_FUNCTION_RIGHT = 'x' . PHP_EOL;
    const FROM_INTERFACE = HasSeparator::SEPARATOR . 'z';
    const LITERALS = 'a' . 'b';
    const EMPTY_LITERALS = '' . '';
    const BOTH_UNKNOWN = PHP_EOL . PHP_EOL;
    const NOT_CONCAT = PHP_EOL;

    public static function check(): void {
        $a = self::DOTTED;
        assertType('"k."', $a);
        $_a = $a;
        $b = self::TYPED;
        assertType('"k:"', $b);
        $_b = $b;
        $c = self::FROM_FUNCTION_LEFT;
        assertType('"\nx"|"\r\nx"', $c); // mir says `non-empty-string`; `PHP_EOL` is either line ending.
        $_c = $c;
        $d = self::FROM_FUNCTION_RIGHT;
        assertType('"x\n"|"x\r\n"', $d); // mir says `non-empty-string`; `PHP_EOL` is either line ending.
        $_d = $d;
        $e = self::FROM_INTERFACE;
        assertType("'-z'", $e); // mir says `non-empty-string`.
        $_e = $e;
        $f = self::LITERALS;
        assertType('"ab"', $f);
        $_f = $f;
        $g = self::EMPTY_LITERALS;
        assertType('""', $g);
        $_g = $g;
        $h = self::BOTH_UNKNOWN;
        assertType('"\n\n"|"\n\r\n"|"\r\n\n"|"\r\n\r\n"', $h); // mir says `mixed`; `PHP_EOL` is either line ending.
        $_h = $h;
        $i = self::NOT_CONCAT;
        assertType('"\n"|"\r\n"', $i); // mir says `mixed`; `PHP_EOL` is either line ending.
        $_i = $i;
    }

    /** @param non-empty-string $s */
    public static function need(string $s): void {}

    public static function use(): void {
        self::need(self::DOTTED);
        self::need(self::TYPED);
        self::need(self::FROM_INTERFACE);
    }

    public static function fillKeys(): void {
        $filled = array_fill_keys([self::DOTTED], 1);
        assertType("array{'k.': 1}", $filled); // mir says `non-empty-array<"k.", 1>`.
        $_filled = $filled;
        $_ = $filled;
    }
}

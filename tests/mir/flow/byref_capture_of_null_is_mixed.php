<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/byref_capture_of_null_is_mixed.phpt. See README.md.
//
// A by-ref capture of a variable holding only `null` is `mixed` inside the
// closure, since sibling closures fill it in.

namespace MirByrefCaptureOfNullIsMixed;

use function PHPStan\Testing\assertType;

function sibling(): void {
    $seen = null;
    $set = function (string $id) use (&$seen) { $seen = $id; };
    $chk = function (string $id) use (&$seen) {
        assertType('null|string', $seen); // mir says `mixed`; the sibling closure's write is all that can reach it.
        return $id === $seen;
    };
    $set('a');
    $chk('a');
}

function nullableUnion(?string $init): void {
    $seen = $init;
    $chk = function (string $id) use (&$seen) {
        assertType('string|null', $seen);
        return $id === $seen;
    };
    $chk('a');
}

function literalWidens(): void {
    $n = 0;
    $f = function () use (&$n) {
        assertType('0', $n); // mir says `int`.
        return $n === 5;
    };
    $f();
}

function byValueKeepsNull(): void {
    $seen = null;
    $chk = function (string $id) use ($seen) {
        return $id === $seen;
    };
    $chk('a');
}

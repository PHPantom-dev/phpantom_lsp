<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/byref_closure_capture_write.phpt. See README.md.
//
// A closure writing a by-reference capture (`use (&$x)`) updates the parent
// variable: the write is merged back after the closure literal, so later
// reads see the written type instead of the pre-closure one.

namespace MirByrefClosureCaptureWrite;

use function PHPStan\Testing\assertType;

function keyWrite(): void {
    $arr = [];
    $fill = function () use (&$arr) {
        $arr['k'] = 1;
    };
    $fill();
    echo $arr['k'];
}

function scalarWrite(): void {
    $n = 0;
    $inc = function () use (&$n) {
        $n = 'done';
    };
    $inc();
    assertType("'done'", $n); // mir says `int|string`.
    $_ = $n;
}

function appendWrite(): void {
    $items = [];
    $add = function (int $i) use (&$items) {
        $items[] = $i;
    };
    $add(1);
    assertType('non-empty-list<int>', $items); // mir says `list<int>`.
    $_ = $items;
}

function byValueUnaffected(): void {
    $n = 0;
    $f = function () use ($n) {
        $n = 'x';
    };
    $f();
    assertType('0', $n);
    $_ = $n;
}

function conditionalWrite(bool $b): void {
    $r = null;
    $f = function () use (&$r) {
        if ($b ?? false) {
            $r = 5;
        }
    };
    $f();
    assertType('null|5', $r); // mir says `mixed`.
    $_ = $r;
}

function arrowFnIsByValue(): void {
    $n = 0;
    $f = fn() => $n = 'x';
    $f();
    assertType('0', $n);
    $_ = $n;
}

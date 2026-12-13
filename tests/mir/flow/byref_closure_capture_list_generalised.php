<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/flow/byref_closure_capture_list_generalised.phpt. See README.md.
//
// A by-ref capture that a closure appends to becomes a list of the written
// value type, since the closure may run any number of times.

namespace MirByrefClosureCaptureListGeneralised;

use function PHPStan\Testing\assertType;

class Emitter {
    public function on(callable $f): void { $f(1); }
}

function appendParam(Emitter $e): void {
    $items = [];
    $e->on(function (int $n) use (&$items) { $items[] = $n; });
    assertType('list<int>', $items);
    $_ = $items;
    echo $items[1];
}

function appendTwice(Emitter $e): void {
    $items = [];
    $e->on(function (int $n) use (&$items) {
        $items[] = $n;
        $items[] = 'x';
    });
    assertType('list<int|"x">', $items);
    $_ = $items;
    echo $items[3];
}

function appendToSeededList(Emitter $e): void {
    $items = ['a'];
    $e->on(function (int $n) use (&$items) { $items[] = $n; });
    echo $items[2];
}

function appendInBranch(Emitter $e): void {
    $items = [];
    $e->on(function (int $n) use (&$items) {
        if ($n > 0) {
            $items[] = $n;
        }
    });
    echo $items[1];
}

function appendInNestedClosure(Emitter $e): void {
    $items = [];
    $e->on(function () use (&$items, $e) {
        $e->on(function (int $n) use (&$items) { $items[] = $n; });
    });
    echo $items[1];
}

function keyedWriteStaysShape(Emitter $e): void {
    $items = [];
    $e->on(function (int $n) use (&$items) { $items['a'] = $n; });
    echo $items['b'];
}

function byValueStaysEmpty(Emitter $e): void {
    $items = [];
    $e->on(function (int $n) use ($items) { $items[] = $n; });
    echo $items[0];
}

function noWriteStaysEmpty(Emitter $e): void {
    $items = [];
    $e->on(function (int $n) use (&$items) { return count($items); });
    echo $items[0];
}

<?php
namespace InnerLoopCounter;
use function PHPStan\Testing\assertType;

/** @param list<int> $items */
function a(array $items): void {
    $n = 0;
    foreach ($items as $item) {
        do {
            $n++;
        } while ($n < 5);
        assertType('int<5, max>', $n);
    }
    assertType('0|int<5, max>', $n);
}

/** @param list<int> $items */
function b(array $items): void {
    $n = 0;
    foreach ($items as $item) {
        while ($n < 5) {
            $n++;
        }
        assertType('int<5, max>', $n);
    }
    assertType('0|int<5, max>', $n);
}

/** @param list<int> $items */
function c(array $items): void {
    $n = 0;
    foreach ($items as $item) {
        again:
        $n++;
        if ($n < 5) {
            goto again;
        }
        assertType('int<5, max>', $n);
    }
    assertType('0|int<5, max>', $n);
}

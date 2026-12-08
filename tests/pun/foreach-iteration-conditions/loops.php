<?php
// Ported from Pun (MIT): crates/pun-analyse/tests/fixtures/foreach-iteration-conditions/loops.php. See README.md.

namespace ForeachIterationConditions;


function direct(array $items)
{
    $depth = 0;

    foreach ($items as $item) {
        if ($item === '(') {
            $depth++;
        }

        if ($item === ')') {
            assertType('int<0, max>', $depth);
        }
    }
}

function copied(array $items)
{
    $depth = 0;

    foreach ($items as $value) {
        $item = $value;

        if ($item === '(') {
            $depth++;
        }

        if ($item === ')') {
            assertType('int<0, max>', $depth);
        }
    }
}

function keyGuard(array $items)
{
    $depth = 0;

    foreach ($items as $key => $item) {
        if ($key === 0) {
            $depth++;
        }

        if ($key === 1) {
            assertType('int<0, max>', $depth);
        }
    }
}

function guardBefore(array $items)
{
    $depth = 0;

    foreach ($items as $item) {
        if ($item === ')') {
            assertType('int<0, max>', $depth);
        }

        if ($item === '(') {
            $depth++;
        }
    }
}

function boolFlag(array $items)
{
    $open = false;

    foreach ($items as $item) {
        if ($item === '(') {
            $open = true;
        }

        if ($item === ')' && $open) {
            echo 'closed';
        }
    }
}

function assigned(array $items)
{
    $last = null;

    foreach ($items as $item) {
        if ($item === 'a') {
            $last = 'seen';
        }

        if ($item === 'b') {
            assertType('\'seen\'|null', $last);
        }
    }
}

/** @param list<int> $items */
function typedCount(array $items)
{
    $count = 0;

    foreach ($items as $item) {
        if ($item === 1) {
            $count++;
        }

        if ($item === 2) {
            assertType('int<0, max>', $count);
        }
    }
}

function split(array $pieces): array
{
    $parts = [''];
    $depth = 0;

    foreach ($pieces as $piece) {
        if ($depth === 0 && $piece === ',') {
            $parts[] = '';

            continue;
        }

        if ($piece === '(') {
            $depth++;
        }

        if ($piece === ')' && $depth > 0) {
            $depth--;
        }
    }

    return $parts;
}

/** @param array{a: 1, b: 2} $map */
function constantPairs(array $map)
{
    foreach ($map as $key => $value) {
        if ($key === 'a') {
            assertType('1', $value);
        }
    }
}

function nested(array $rows)
{
    foreach ($rows as $row) {
        $depth = 0;

        foreach ($row as $cell) {
            if ($cell === '(') {
                $depth++;
            }

            if ($cell === ')') {
                assertType('int<0, max>', $depth);
            }
        }
    }
}

/** @param list<string> $items */
function whileLoop(array $items)
{
    $depth = 0;

    while (($item = array_shift($items)) !== null) {
        if ($item === '(') {
            $depth++;
        }

        if ($item === ')') {
            assertType('int<0, max>', $depth); // SKIP: a variable a `while` condition assigns keeps the facts of the iteration before
        }
    }
}

function unchangedGuard(array $items, mixed $mode)
{
    $depth = 0;

    foreach ($items as $item) {
        if ($mode === '(') {
            $depth++;
        }

        if ($mode === ')') {
            assertType('0', $depth); // PHPStan says `int<0, max>`; PHPantom is more precise here: `$mode` is the same in every iteration, so the depth never counted up
        }
    }
}

function whileUnchangedGuard(int $n, mixed $mode)
{
    $depth = 0;

    while ($n-- > 0) {
        if ($mode === '(') {
            $depth++;
        }

        if ($mode === ')') {
            assertType('0', $depth); // PHPStan says `int<0, max>`; PHPantom is more precise here: `$mode` is the same in every iteration, so the depth never counted up
        }
    }
}

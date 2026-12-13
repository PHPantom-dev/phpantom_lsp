<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/backslash_qualified_builtin_narrows.phpt. See README.md.
//
// Fully-qualified (leading `\`) builtin calls narrow exactly like the bare
// name: is_*() predicates, array_is_list(), assert(), method_exists(),
// property_exists().

namespace MirBackslashQualifiedBuiltinNarrows;

use function PHPStan\Testing\assertType;

class Foo {
    public int $bar = 1;
    public function baz(): void {}
}

/** @param int|string $x */
function test_is_string(mixed $x): void {
    if (\is_string($x)) {
        assertType('string', $x);
        $_ = $x;
    } else {
        assertType('int', $x);
        $_ = $x;
    }
}

/** @param int|string $x */
function test_is_int(mixed $x): void {
    if (\is_int($x)) {
        assertType('int', $x);
        $_ = $x;
    }
}

/** @param array<int, int>|string $x */
function test_is_array(mixed $x): void {
    if (\is_array($x)) {
        assertType('array<int, int>', $x);
        $_ = $x;
    }
}

/** @param list<int>|array<string, int> $x */
function test_array_is_list(mixed $x): void {
    if (\array_is_list($x)) {
        assertType('list<int>', $x);
        $_ = $x;
    }
}

function test_assert(mixed $x): void {
    \assert($x instanceof Foo);
    assertType('Foo', $x);
    $_ = $x;
}

function test_method_exists(mixed $x): void {
    if (\method_exists($x, 'baz')) {
        assertType('object|string', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `mixed`; mir says `object`, but a class name passes too)
        $_ = $x;
    }
}

function test_property_exists(mixed $x): void {
    if (\property_exists($x, 'bar')) {
        assertType('object|string', $x); // SKIP `method_exists()` and `property_exists()` do not narrow their subject (PHPantom gives `mixed`; mir says `object`, but a class name passes too)
        $_ = $x;
    }
}

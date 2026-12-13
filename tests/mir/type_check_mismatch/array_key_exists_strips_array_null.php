<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/array_key_exists_strips_array_null.phpt. See README.md.
//
// array_key_exists()/key_exists() throw a TypeError on a null 2nd arg, so
// reaching either branch proves the array argument itself wasn't null, for
// var/prop/static-prop receivers alike.

namespace MirArrayKeyExistsStripsArrayNull;

use function PHPStan\Testing\assertType;

/** @param array{a: int}|null $arr */
function test_var_true_branch(?array $arr): void {
    if (array_key_exists('a', $arr)) {
        assertType('array{a: int}', $arr);
        $_ = 1;
    }
}

/** @param array{a?: int}|null $arr */
function test_var_false_branch(?array $arr): void {
    if (!array_key_exists('a', $arr)) {
        assertType('array{}', $arr); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array{}`; without the `null` it is right; mir says `array{a?: int}`)
        $_ = 1;
    }
}

class Bag {
    /** @var array{a: int}|null */
    public ?array $data = null;
}

function test_prop_true_branch(Bag $bag): void {
    if (array_key_exists('a', $bag->data)) {
        assertType('array{a: int}', $bag->data);
        $_ = 1;
    }
}

function test_prop_false_branch(Bag $bag): void {
    if (!array_key_exists('a', $bag->data)) {
        // 'a' is declared required (non-optional) on a lone, non-union
        // shape — treated as a hint, not proof, so the shape itself is
        // left unchanged; only null is stripped (reachability-proven).
        assertType('never', $bag->data); // mir says `array{a: int}`; a sealed shape with a required `a` cannot lack it, as PHPStan reads it.
        $_ = 1;
    }
}

class StaticBag {
    /** @var array{a: int}|null */
    public static ?array $data = null;
}

function test_static_prop_true_branch(): void {
    if (array_key_exists('a', StaticBag::$data)) {
        assertType('array{a: int}', StaticBag::$data);
        $_ = 1;
    }
}

/** @param array{a: int}|null $arr */
function test_still_nullable_outside_condition(?array $arr): void {
    assertType('array{a: int}|null', $arr);
    $_ = 1;
    array_key_exists('a', $arr);
}

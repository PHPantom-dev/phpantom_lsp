<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/in_array_array_search_strip_haystack_null.phpt. See README.md.
//
// in_array()/array_search() type-hint the haystack as non-nullable array —
// reaching either branch of the condition proves it wasn't null, regardless
// of which branch, for var/prop/static-prop receivers alike.

namespace MirInArrayArraySearchStripHaystackNull;

use function PHPStan\Testing\assertType;

/** @param array<string, int>|null $haystack */
function test_in_array_true_branch(string $needle, ?array $haystack): void {
    if (in_array($needle, $haystack)) {
        assertType('array<string, int>', $haystack); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array<string, int>|null`)
        $_ = 1;
    }
}

/** @param array<string, int>|null $haystack */
function test_in_array_false_branch(string $needle, ?array $haystack): void {
    if (!in_array($needle, $haystack)) {
        assertType('array<string, int>', $haystack); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array<string, int>|null`)
        $_ = 1;
    }
}

/** @param array<string, int>|null $haystack */
function test_array_search_not_false(string $needle, ?array $haystack): void {
    if (array_search($needle, $haystack) !== false) {
        assertType('non-empty-array<string, int>', $haystack); // mir says `array<string, int>`.
        $_ = 1;
    }
}

class Bag {
    /** @var array<string, int>|null */
    public ?array $items = null;
}

function test_in_array_prop_receiver(string $needle, Bag $bag): void {
    if (in_array($needle, $bag->items)) {
        assertType('array<string, int>', $bag->items); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array<string, int>|null`)
        $_ = 1;
    }
}

class StaticBag {
    /** @var array<string, int>|null */
    public static ?array $items = null;
}

function test_in_array_static_prop_receiver(string $needle): void {
    if (in_array($needle, StaticBag::$items)) {
        assertType('array<string, int>', StaticBag::$items); // SKIP T104: A check on a property or array element does not prove its container exists (PHPantom gives `array<string, int>|null`)
        $_ = 1;
    }
}

/** @param array<string, int>|null $haystack */
function test_haystack_still_nullable_outside_condition(string $needle, ?array $haystack): void {
    assertType('array<string, int>|null', $haystack);
    $_ = 1;
    in_array($needle, $haystack);
}

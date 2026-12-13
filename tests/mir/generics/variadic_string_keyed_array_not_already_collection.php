<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/variadic_string_keyed_array_not_already_collection.phpt. See README.md.
//
// `@param array<string,int> ...$maps` binds each variadic argument to a
// whole `array<string,int>` map (`$maps` is `list<array<string,int>>`) — a
// string-only key means the docblock describes the PER-ARGUMENT type, not
// the aggregate, unlike an int-keyed `array<int,V>`/`list<V>` which IS
// already the aggregate.

namespace MirVariadicStringKeyedArrayNotAlreadyCollection;

use function PHPStan\Testing\assertType;

/** @param array<string,int> ...$maps */
function stringKeyed(...$maps): void {
    foreach ($maps as $m) {
        assertType('array<string, int>', $m);
        $_ = $m;
    }
}

// Negative: an int-keyed (or unspecified-key) array/list docblock already
// directly describes $sets/$lists's own aggregate shape — the existing,
// unaffected behavior this fix must not disturb.
/** @param array<int,int> ...$sets */
function intKeyed(...$sets): void {
    assertType('array<int|string, array<int, int>>', $sets); // mir says `array<int, int>`; the tag types each variadic argument, so the parameter is an array of them.
    $_ = $sets;
}

/** @param list<int> ...$lists */
function listKeyed(...$lists): void {
    assertType('array<int|string, list<int>>', $lists); // mir says `list<int>`; the tag types each variadic argument, so the parameter is an array of them.
    $_ = $lists;
}

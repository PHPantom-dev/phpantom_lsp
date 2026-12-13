<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/bare_assert_narrows_array_key_all_call_kinds.phpt. See README.md.
//
// A bare-statement (unconditional) `@psalm-assert Type $arr['key']` call
// never applied the array-key-targeted narrowing at all -- function.rs,
// method.rs, and static_call.rs each hand-duplicated their own hardcoded
// var/prop/static-prop application loop for this call shape, none of which
// ever read `assertion.param_key`. Now routed through the same shared
// apply_one_assertion the conditional if-true/if-false dispatch uses.

namespace MirBareAssertNarrowsArrayKeyAllCallKinds;

use function PHPStan\Testing\assertType;

/** @psalm-assert string $arr['key'] */
function assertHasKeyFn(array $arr): void {}

/** @param array{key?: string} $c */
function testFreeFunction(array $c): void {
    assertHasKeyFn($c);
    assertType('array{key: string}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `never`)
    $_ = 1;
}

class Validator {
    /** @psalm-assert string $arr['key'] */
    public function assertHasKeyMethod(array $arr): void {}

    /** @psalm-assert string $arr['key'] */
    public static function assertHasKeyStatic(array $arr): void {}
}

/** @param array{key?: string} $c */
function testMethod(Validator $v, array $c): void {
    $v->assertHasKeyMethod($c);
    assertType('array{key: string}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `never`)
    $_ = 1;
}

/** @param array{key?: string} $c */
function testStaticMethod(array $c): void {
    Validator::assertHasKeyStatic($c);
    assertType('array{key: string}', $c); // SKIP An assertion about an array key makes the array `never` (PHPantom gives `never`)
    $_ = 1;
}

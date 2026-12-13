<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/mir_check_supports_arbitrary_expressions.phpt. See README.md.
//
// `@mir-check EXPR is TYPE` now parses EXPR as a real PHP expression and
// runs it through the same inference every other expression goes through,
// instead of only supporting a bare `$variable` name. Property access,
// array/shape keys, static property access, chained/nested access, and
// method-call return types are all checkable directly, with no intermediate
// `$x = EXPR;` assignment needed. Each case below has both a passing
// (correct) assertion and a failing (deliberately wrong) one, so a mismatch
// is proven to still be caught rather than the check silently always
// passing.

namespace MirMirCheckSupportsArbitraryExpressions;

use function PHPStan\Testing\assertType;

class Holder {
    public bool|string $flag = true;
}

function checksPropertyDirectly(Holder $h): void {
    if ($h->flag === true) {
        assertType('true', $h->flag);
        $_ = null;
    }
}

function checksPropertyDirectlyMismatch(Holder $h): void {
    if ($h->flag === true) {
        assertType('true', $h->flag); // mir says `false`.
        $_ = null;
    }
}

/**
 * @param array{name: string, age?: int} $arr
 */
function checksArrayShapeKeyDirectly(array $arr): void {
    if (isset($arr['age'])) {
        assertType('int', $arr['age']);
        $_ = null;
    }
}

/**
 * @param array{name: string, age?: int} $arr
 */
function checksArrayShapeKeyDirectlyMismatch(array $arr): void {
    if (isset($arr['age'])) {
        assertType('int', $arr['age']); // mir says `string`; the check in mir's fixture is deliberately wrong.
        $_ = null;
    }
}

/**
 * @param array{a: array{b: int}} $arr
 */
function checksNestedShapeKeyDirectly(array $arr): void {
    assertType('int', $arr['a']['b']);
    $_ = null;
}

/**
 * @param array{a: array{b: int}} $arr
 */
function checksNestedShapeKeyDirectlyMismatch(array $arr): void {
    assertType('int', $arr['a']['b']); // mir says `string`; the check in mir's fixture is deliberately wrong.
    $_ = null;
}

class Service {
    protected static ?string $name = null;

    public static function checksStaticPropDirectly(): void {
        if (self::$name !== null) {
            assertType('string', self::$name);
            $_ = null;
        }
    }

    public static function checksStaticPropDirectlyMismatch(): void {
        if (self::$name !== null) {
            assertType('string', self::$name); // mir says `int`; the check in mir's fixture is deliberately wrong.
            $_ = null;
        }
    }

    public function getStatus(): string {
        return 'ok';
    }
}

function checksMethodCallReturnTypeDirectly(Service $s): void {
    assertType('string', $s->getStatus());
    $_ = null;
}

function checksMethodCallReturnTypeDirectlyMismatch(Service $s): void {
    assertType('string', $s->getStatus()); // mir says `int`; the check in mir's fixture is deliberately wrong.
    $_ = null;
}

class Inner {
    public bool|string $value = true;
}

class Outer {
    public Inner $inner;
}

// Chained (two-level) property access: read the real, current type, whether
// or not narrowing.rs happens to have narrowed it — a property chain like
// this isn't narrowed today (a separate, pre-existing limitation of
// narrowing.rs's single-hop extract_prop_access, not of @mir-check itself),
// so the honest expectation here is the declared union, unnarrowed.
function checksChainedPropertyDirectly(Outer $o): void {
    assertType('bool|string', $o->inner->value);
    $_ = null;
}

function checksChainedPropertyDirectlyMismatch(Outer $o): void {
    assertType('bool|string', $o->inner->value); // mir says `true`; the check in mir's fixture is deliberately wrong.
    $_ = null;
}

function checksNullsafeChainDirectly(?Inner $i): void {
    if ($i?->value !== null) {
        assertType('bool|string', $i?->value);
        $_ = null;
    }
}

function checksNullsafeChainDirectlyMismatch(?Inner $i): void {
    if ($i?->value !== null) {
        assertType('bool|string', $i?->value); // mir says `int`; the check in mir's fixture is deliberately wrong.
        $_ = null;
    }
}


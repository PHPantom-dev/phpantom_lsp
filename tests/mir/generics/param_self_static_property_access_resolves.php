<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/param_self_static_property_access_resolves.phpt. See README.md.
//
// Property access through a `self`/`static`-typed *parameter* (not `$this`)
// resolves the real property type — `resolve_property_type` only matched
// `TNamedObject`, so a param stored as `TSelf`/`TStaticObject` (per `@param
// self`/`@param static`) fell through to `mixed`.

namespace MirParamSelfStaticPropertyAccessResolves;

use function PHPStan\Testing\assertType;

class Point {
    public int $x = 0;

    /** @param self $other */
    public function distanceTo($other): int {
        assertType('int', $other->x);
        $_ = 1;
        return $other->x;
    }

    /** @param static $other */
    public function sameXAs($other): int {
        assertType('int', $other->x);
        $_ = 1;
        return $other->x;
    }
}

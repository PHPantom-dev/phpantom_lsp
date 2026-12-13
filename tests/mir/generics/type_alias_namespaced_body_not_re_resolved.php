<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/generics/type_alias_namespaced_body_not_re_resolved.phpt. See README.md.
//
// Class names in a `@psalm-type` body resolve once against the declaring
// namespace (no `A\B\A\B\Item`) in every position that expands the alias.

namespace A\B;

use function PHPStan\Testing\assertType;

class Item {}
class Sub {}

/**
 * @psalm-type Items = array<int, Item>
 * @psalm-type Nested = list<\A\B\Item>
 * @psalm-type Rel = Sub|null
 */
class Box {
    /** @var Items */
    public array $p = [];

    /**
     * @psalm-type Local = Item|null
     * @param Local $l
     * @param Nested $n
     * @param Rel $r
     * @return Items
     */
    public function f($l, $n, $r) {
        assertType('A\\B\\Item|null', $l); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `Local`)
        echo 1;
        assertType('list<A\\B\\Item>', $n);
        echo 1;
        assertType('A\\B\\Sub|null', $r);
        echo 1;
        /** @var Items $v */
        $v = $GLOBALS['x'];
        assertType('array<int, A\\B\\Item>', $v);
        echo 1;
        $c = /** @return Items */ function () { return []; };
        $x = $c();
        assertType('array<int, A\\B\\Item>', $x); // SKIP A closure's `@return` written above it is not read (PHPantom gives `array{}`)
        echo 1;
        $y = $this->p;
        assertType('array<int, A\\B\\Item>', $y);
        echo 1;
        return [];
    }
}

/**
 * @psalm-type MI = Item|null
 * @param MI $i
 * @return MI
 */
function fx($i) {
    assertType('A\\B\\Item|null', $i); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `MI`)
    echo 1;
    return $i;
}
$o = fx(null);
assertType('A\\B\\Item|null', $o); // SKIP T89: `@phpstan-type` and `@phpstan-import-type` above a function or method (PHPantom gives `MI`)
echo 1;

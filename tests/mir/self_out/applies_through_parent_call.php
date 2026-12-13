<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/self_out/applies_through_parent_call.phpt. See README.md.
//
// @psalm-self-out also retypes $this when the method is reached through
// parent::/self::/static:: call syntax, not just `$obj->method()`.

namespace MirAppliesThroughParentCall;

use function PHPStan\Testing\assertType;

class Base {
    /** @psalm-self-out Ready */
    public function init(): void {}
}
class Ready extends Base {}

class Child extends Base {
    public function setup(): void {
        parent::init();
        assertType('Ready', $this); // SKIP `@psalm-self-out` on `$this` is not applied through `parent::` or `static::`, and intersects instead of replacing (PHPantom gives `$this(Child)`)
        $_ = 1;
    }
}

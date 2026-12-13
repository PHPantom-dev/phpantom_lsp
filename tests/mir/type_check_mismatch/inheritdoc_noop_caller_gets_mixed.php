<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/inheritdoc_noop_caller_gets_mixed.phpt. See README.md.
//
// Without @inheritdoc, a child method's return type at call sites remains
// what the method itself declares (mixed here), not what the parent's
// docblock says. The @mir-check below would fail if the child silently
// inherited Cat.

namespace MirInheritdocNoopCallerGetsMixed;

use function PHPStan\Testing\assertType;

class Cat {}

abstract class Base {
    /** @return Cat */
    abstract public function make(): mixed;
}

class Child extends Base {
    public function make(): mixed {
        return new Cat();
    }
}

function test(Child $c): void {
    $result = $c->make();
    assertType('Cat', $result); // mir says `mixed`; the parent's `@return` is inherited, as PHPStan inherits it.
    echo get_class($result);
}

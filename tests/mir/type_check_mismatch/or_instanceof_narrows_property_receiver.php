<?php
// Ported from mir (MIT)
// crates/mir-analyzer/tests/fixtures/by-kind/type_check_mismatch/or_instanceof_narrows_property_receiver.phpt. See README.md.
//
// `$this->prop instanceof A || $this->prop instanceof B` must narrow the
// property like its plain-variable counterpart already does.

namespace MirOrInstanceofNarrowsPropertyReceiver;

use function PHPStan\Testing\assertType;

interface A {}
interface B {}

class Foo {
    public A|B|int $prop;

    // Positive: narrows away the `int` alternative.
    public function test(): void {
        if ($this->prop instanceof A || $this->prop instanceof B) {
            echo get_class($this->prop);
        }
    }
}

class Bar {
    public A|int $a;
    public B|int $b;

    // Negative: two different receivers must not be merged.
    public function test(A $other): void {
        if ($this->a instanceof A || $other instanceof B) {
            assertType('A|int', $this->a);
            $x = $this->a;
            $_ = $x;
        }
    }
}
